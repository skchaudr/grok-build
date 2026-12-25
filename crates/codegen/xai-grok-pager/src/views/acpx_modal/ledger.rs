use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::acpx::bundle::{NodeState, Outcome, RunStatus, RunSummary, fmt_duration};
use crate::acpx::sessions::SessionSummary;
use crate::render::line_utils::truncate_str;
use crate::theme::Theme;
use crate::views::action_menu::MenuItem;
use crate::views::traces_modal::fmt_age;

mod lines;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerTab {
    Flows,
    Sessions,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LedgerOutcome {
    Unchanged,
    Changed,
    OpenRun(PathBuf),
    OpenSession(SessionSummary),
    Copy(String),
    Rescan,
    SetRunHidden { id: String, hidden: bool },
    /// A theme picked in the filters popup.
    Theme(String),
    Close,
}

/// The gate this run answered: read from this run's own input, written by `bundle::gate_input` when a gate answer
/// starts the next flow file. `projections/run.json` -> `input.gate = { "runId": <the waiting run>, "node": .., "choice": .. }`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GateAnswer {
    pub run_id: String,   // input.gate.runId: the run that was waiting at the gate
    pub choice: String,   // input.gate.choice: the label that was picked
}

/// One logical line supplied by the modal for narrow inline preview rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct InlinePreviewLine {
    pub(super) text: String,
    pub(super) cursor: bool,
    pub(super) selected: bool,
}

/// How many step marks a runs-list row shows at most. A workflow with
/// hundreds of nodes would otherwise stretch the marks column past every
/// other column; the run view keeps the full picture.
const RAIL_MARKS_CAP: usize = 24;

/// Per-run facts the parent loads (cached) so the ledger does no I/O.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowExtra {
    pub rail: Vec<NodeState>,
    pub executed: Option<Vec<(String, Outcome)>>,
    pub agents: String,
    pub stalled: bool,
    pub question: Option<String>,
    pub answers: Option<GateAnswer>,
    pub flow_path: Option<PathBuf>,
    pub record_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlowOrder {
    Sections,
    Grouped,
    Recent,
    Name,
}

impl FlowOrder {
    fn label(self) -> &'static str {
        match self {
            Self::Sections => "sections",
            Self::Grouped => "grouped",
            Self::Recent => "recent",
            Self::Name => "name",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Sections => Self::Grouped,
            Self::Grouped => Self::Recent,
            Self::Recent => Self::Name,
            Self::Name => Self::Sections,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionOrder {
    Recent,
    Name,
}

impl SessionOrder {
    fn label(self) -> &'static str {
        match self {
            Self::Recent => "recent",
            Self::Name => "name",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Recent => Self::Name,
            Self::Name => Self::Recent,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionKind {
    WaitingForInput,
    Running,
    RecentOutcomes,
}

impl SectionKind {
    fn label(self) -> &'static str {
        match self {
            Self::WaitingForInput => "Waiting for input",
            Self::Running => "Running",
            Self::RecentOutcomes => "Recent outcomes",
        }
    }

    fn color(self, theme: &Theme) -> Color {
        match self {
            Self::WaitingForInput => theme.warning,
            Self::Running => theme.accent_running,
            Self::RecentOutcomes => theme.gray_dim,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct WaitingGroupKey {
    flow_name: String,
    source_root: PathBuf,
    recorded_flow_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FlowSelection {
    Run(String),
    WaitingGroup(WaitingGroupKey),
}

#[derive(Debug, Clone)]
enum FlowGroupKind {
    Single,
    FinishedGroup(String),
    WaitingGroup(WaitingGroupKey),
}

#[derive(Debug, Clone)]
struct FlowGroupEntry {
    /// Representative run index in `runs` (newest member for a group).
    rep_idx: usize,
    /// Member indices in `runs` ordered newest-first (`members[0] == rep_idx`).
    members: Vec<usize>,
    kind: FlowGroupKind,
}

#[derive(Debug, Clone)]
enum GroupRef {
    Finished { key: String, rep_run_id: String },
    Waiting { key: WaitingGroupKey },
}

#[derive(Debug, Clone)]
enum VisibleFlowItem {
    Run {
        run_idx: usize,
        /// When this row represents a group of 2+ finished runs: `(member_count, expanded)`.
        group_rep: Option<(usize, bool)>,
        /// True when this row is a member inside an expanded finished or waiting group.
        is_child: bool,
        /// When this row belongs to a group (rep or child).
        group_ref: Option<GroupRef>,
    },
    WaitingGroup {
        key: WaitingGroupKey,
        count: usize,
        expanded: bool,
        latest_updated_ms: i64,
    },
}

impl VisibleFlowItem {
    fn selection(&self, runs: &[RunSummary]) -> Option<FlowSelection> {
        match self {
            Self::Run { run_idx, .. } => runs
                .get(*run_idx)
                .map(|r| FlowSelection::Run(r.run_id.clone())),
            Self::WaitingGroup { key, .. } => Some(FlowSelection::WaitingGroup(key.clone())),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionValueStyle {
    Primary,
    Warning,
    Error,
    Muted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContinuationStyle {
    Warning,
    Muted,
    Preview { cursor: bool, selected: bool },
    SectionField(SectionValueStyle),
}

#[derive(Debug, Clone)]
enum FlowListRow {
    Header { kind: SectionKind, count: usize },
    Blank,
    Run {
        idx: usize,
        group_rep: Option<(usize, bool)>,
        is_child: bool,
    },
    WaitingGroup {
        key: WaitingGroupKey,
        count: usize,
        expanded: bool,
        latest_updated_ms: i64,
    },
    Continuation {
        indent: usize,
        prefix: &'static str,
        text: String,
        style: ContinuationStyle,
    },
}

impl FlowListRow {
    fn is_selectable(&self) -> bool {
        matches!(self, Self::Run { .. } | Self::WaitingGroup { .. })
    }
}

pub struct LedgerState {
    tab: LedgerTab,
    runs: Vec<RunSummary>,
    extras: HashMap<String, RowExtra>,
    answered: HashMap<String, String>,
    sessions: Vec<SessionSummary>,

    // Per-tab filter, order, active-only, selection & scroll
    flow_filter: String,
    flow_active_only: bool,
    hidden_runs: HashSet<String>,
    show_hidden: bool,
    flow_order: FlowOrder,
    /// Extra row columns (rail, agents, duration, inline path) in the non-Sections orders. Off by default.
    flow_columns: bool,
    flow_selection: Option<FlowSelection>,
    flow_scroll: usize,
    flow_expanded_groups: HashSet<String>,
    flow_expanded_waiting_groups: HashSet<WaitingGroupKey>,
    inline_preview: Option<Vec<InlinePreviewLine>>,

    session_filter: String,
    session_active_only: bool,
    session_order: SessionOrder,
    session_selected_id: Option<String>,
    session_scroll: usize,

    filter_open: bool,
    last_render_height: usize,
    last_render_width: usize,

    // The one-line list (lines.rs).
    /// The run the list is on; a run that left the list puts it on the first row.
    line_run: Option<String>,
    line_scroll: usize,
    /// The runs' order: newest first, or by workflow name.
    line_order: SessionOrder,
    /// The `c` popup while it is open.
    filters: Option<lines::Filters>,
}

impl Default for LedgerState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod column_toggle_tests {
    use super::*;

    fn press(state: &mut LedgerState, c: char) -> LedgerOutcome {
        state.handle_key(&KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
    }

}

impl LedgerState {
    pub fn new() -> Self {
        Self {
            tab: LedgerTab::Flows,
            runs: Vec::new(),
            extras: HashMap::new(),
            answered: HashMap::new(),
            sessions: Vec::new(),

            flow_filter: String::new(),
            flow_active_only: false,
            hidden_runs: HashSet::new(),
            show_hidden: false,
            flow_order: FlowOrder::Sections,
            flow_columns: false,
            flow_selection: None,
            flow_scroll: 0,
            flow_expanded_groups: HashSet::new(),
            flow_expanded_waiting_groups: HashSet::new(),
            inline_preview: None,

            session_filter: String::new(),
            session_active_only: false,
            session_order: SessionOrder::Recent,
            session_selected_id: None,
            session_scroll: 0,

            filter_open: false,
            last_render_height: 14,
            last_render_width: 100,

            line_run: None,
            line_scroll: 0,
            line_order: SessionOrder::Recent,
            filters: None,
        }
    }

    pub(super) fn set_hidden_runs(&mut self, hidden: HashSet<String>) -> bool {
        if self.hidden_runs == hidden {
            return false;
        }
        self.hidden_runs = hidden;
        self.reconcile_flow_selection();
        true
    }

    pub fn set_runs(&mut self, runs: Vec<RunSummary>) {
        // Mirrored runs arrive after native ones. In the sections order a cursor resting on the
        // newest run follows the newest run; a cursor the operator moved stays on its run.
        let follows_newest = self.flow_order == FlowOrder::Sections
            && self
                .build_flow_entries()
                .first()
                .and_then(|entry| self.runs.get(entry.rep_idx))
                .is_some_and(|run| {
                    self.flow_selection == Some(FlowSelection::Run(run.run_id.clone()))
                });
        self.runs = runs;
        if follows_newest {
            self.flow_selection = None;
            self.flow_scroll = 0;
        }
        self.rebuild_answered();
        self.reconcile_flow_selection();
    }

    pub fn set_extras(&mut self, extras: HashMap<String, RowExtra>) {
        self.extras = extras;
        self.rebuild_answered();
        self.reconcile_flow_selection();
    }

    pub fn answered_choice(&self, run_id: &str) -> Option<&str> {
        if self
            .runs
            .iter()
            .find(|r| r.run_id == run_id)
            .is_some_and(|r| r.status != RunStatus::Waiting)
        {
            return None;
        }
        self.answered.get(run_id).map(String::as_str)
    }

    fn rebuild_answered(&mut self) {
        let mut winners: HashMap<String, (&str, Option<i64>, &str)> = HashMap::new();
        let mut keys: Vec<&String> = self.extras.keys().collect();
        keys.sort();
        for answering_id in keys {
            if let Some(extra) = self.extras.get(answering_id)
                && let Some(ref ans) = extra.answers
            {
                let started = self
                    .runs
                    .iter()
                    .find(|r| &r.run_id == answering_id)
                    .map(|r| r.started_ms);
                let replace = match winners.get(&ans.run_id) {
                    None => true,
                    Some(&(prev_id, prev_started, _)) => match (prev_started, started) {
                        (Some(ps), Some(ns)) => (ns, answering_id.as_str()) > (ps, prev_id),
                        _ => answering_id.as_str() > prev_id,
                    },
                };
                if replace {
                    winners.insert(
                        ans.run_id.clone(),
                        (answering_id.as_str(), started, ans.choice.as_str()),
                    );
                }
            }
        }
        self.answered = winners
            .into_iter()
            .map(|(k, (_, _, choice))| (k, choice.to_string()))
            .collect();
    }

    pub fn selected_run(&self) -> Option<&RunSummary> {
        if self.tab != LedgerTab::Flows {
            return None;
        }
        let FlowSelection::Run(id) = self.flow_selection.as_ref()? else {
            return None;
        };
        self.visible_flow_items().into_iter().find_map(|item| match item {
            VisibleFlowItem::Run { run_idx, .. } => {
                self.runs.get(run_idx).filter(|r| r.run_id == *id)
            }
            VisibleFlowItem::WaitingGroup { .. } => None,
        })
    }

    pub fn selected_waiting_group(&self) -> Option<(&str, usize)> {
        if self.tab != LedgerTab::Flows {
            return None;
        }
        let FlowSelection::WaitingGroup(key) = self.flow_selection.as_ref()? else {
            return None;
        };
        let entry = self.build_flow_entries().into_iter().find(|entry| {
            matches!(&entry.kind, FlowGroupKind::WaitingGroup(k) if k == key)
        })?;
        Some((key.flow_name.as_str(), entry.members.len()))
    }

    pub fn selected_run_is_finished_group(&self) -> bool {
        if self.tab != LedgerTab::Flows {
            return false;
        }
        let Some(FlowSelection::Run(ref id)) = self.flow_selection else {
            return false;
        };
        self.visible_flow_items().into_iter().any(|item| match item {
            VisibleFlowItem::Run {
                run_idx,
                group_rep: Some(_),
                ..
            } => self.runs.get(run_idx).map(|r| &r.run_id) == Some(id),
            _ => false,
        })
    }

    pub(super) fn set_inline_preview(&mut self, lines: Option<Vec<InlinePreviewLine>>) {
        self.inline_preview = lines;
    }

    pub fn set_sessions(&mut self, sessions: Vec<SessionSummary>) {
        self.sessions = sessions;
        self.reconcile_session_selection();
    }

    pub fn tab(&self) -> LedgerTab {
        self.tab
    }

    pub fn any_live(&self) -> bool {
        self.runs
            .iter()
            .any(|r| r.status.is_live() && !self.is_stalled(r))
    }

    pub fn captures_text(&self) -> bool {
        self.filter_open
    }

    pub fn esc_closes(&self) -> bool {
        !self.filter_open && self.active_filter().is_empty()
    }

    /// The list's actions and settings for the `g` menu.
    pub fn menu_items(&self) -> Vec<MenuItem> {
        let ch = KeyCode::Char;
        let flows = self.tab == LedgerTab::Flows;
        let mut items = vec![
            MenuItem::action("Open", KeyCode::Enter),
            MenuItem::action("Filter the list", ch('/')),
        ];
        if flows {
            items.push(MenuItem::toggle("Only active runs", ch('a'), self.flow_active_only));
            items.push(MenuItem::setting("Order", ch('s'), self.flow_order.label()));
            if self.flow_order != FlowOrder::Sections {
                items.push(MenuItem::toggle("Extra columns", ch('c'), self.flow_columns));
            }
            items.push(MenuItem::toggle("Show hidden runs", ch('H'), self.show_hidden));
            let label = if self.show_hidden { "Restore this run" } else { "Hide this run" };
            items.push(MenuItem::action(label, ch('x')));
            items.push(MenuItem::action("Copy the open command", ch('y')));
            items.push(MenuItem::action("Agent turns", ch('l')));
        } else {
            items.push(MenuItem::toggle("Only active turns", ch('a'), self.session_active_only));
            items.push(MenuItem::setting("Order", ch('s'), self.session_order.label()));
            items.push(MenuItem::action("Copy the id", ch('y')));
            items.push(MenuItem::action("Workflow runs", ch('h')));
        }
        items.push(MenuItem::action("Refresh the list", ch('R')));
        items
    }

    pub fn shortcuts(&self) -> Vec<&'static str> {
        if self.filter_open {
            vec!["Enter apply", "Esc clear"]
        } else if self.tab == LedgerTab::Flows {
            vec!["Enter open", "Tab switch", "/ filter", "Esc close"]
        } else {
            vec!["Enter open", "Tab switch", "/ filter", "Esc close"]
        }
    }

    /// Extra row columns show only outside the Sections order, and only when toggled on.
    fn shows_flow_columns(&self) -> bool {
        self.flow_columns && self.flow_order != FlowOrder::Sections
    }

    fn is_stalled(&self, run: &RunSummary) -> bool {
        self.extras
            .get(&run.run_id)
            .map(|e| e.stalled)
            .unwrap_or(false)
    }

    fn is_answered(&self, run: &RunSummary) -> bool {
        run.status == RunStatus::Waiting && self.answered.contains_key(&run.run_id)
    }

    fn active_filter(&self) -> &str {
        match self.tab {
            LedgerTab::Flows => &self.flow_filter,
            LedgerTab::Sessions => &self.session_filter,
        }
    }

    fn active_filter_mut(&mut self) -> &mut String {
        match self.tab {
            LedgerTab::Flows => &mut self.flow_filter,
            LedgerTab::Sessions => &mut self.session_filter,
        }
    }

    fn is_run_active(&self, run: &RunSummary) -> bool {
        matches!(run.status, RunStatus::Running | RunStatus::Waiting)
            && !self.is_stalled(run)
            && !self.is_answered(run)
    }

    fn can_hide(&self, run: &RunSummary) -> bool {
        matches!(run.status, RunStatus::Completed | RunStatus::Failed | RunStatus::TimedOut)
            || self.is_answered(run)
    }

    fn matches_flow_filter(&self, run: &RunSummary) -> bool {
        let hidden = self.hidden_runs.contains(&run.run_id) && self.can_hide(run);
        if hidden != self.show_hidden {
            return false;
        }
        if !self.show_hidden && self.flow_active_only && !self.is_run_active(run) {
            return false;
        }
        let q = self.flow_filter.trim();
        if q.is_empty() {
            return true;
        }
        let q_lower = q.to_lowercase();
        let agents = self
            .extras
            .get(&run.run_id)
            .map(|e| e.agents.as_str())
            .unwrap_or("");
        run.title.to_lowercase().contains(&q_lower)
            || run.flow_name.to_lowercase().contains(&q_lower)
            || run.status.label().to_lowercase().contains(&q_lower)
            || run.run_id.to_lowercase().contains(&q_lower)
            || agents.to_lowercase().contains(&q_lower)
    }

    fn matches_session_filter(&self, s: &SessionSummary) -> bool {
        if self.session_active_only && s.closed {
            return false;
        }
        let q = self.session_filter.trim();
        if q.is_empty() {
            return true;
        }
        let q_lower = q.to_lowercase();
        s.title.to_lowercase().contains(&q_lower)
            || s.agent.to_lowercase().contains(&q_lower)
            || s.cwd.to_lowercase().contains(&q_lower)
            || s.name.to_lowercase().contains(&q_lower)
    }

    fn run_section(&self, run: &RunSummary) -> SectionKind {
        if run.status == RunStatus::Waiting && !self.is_answered(run) {
            SectionKind::WaitingForInput
        } else if run.status == RunStatus::Running {
            SectionKind::Running
        } else {
            SectionKind::RecentOutcomes
        }
    }

    fn is_groupable_finished(run: &RunSummary) -> bool {
        !run.flow_name.is_empty()
            && matches!(
                run.status,
                RunStatus::Completed | RunStatus::Failed | RunStatus::TimedOut
            )
    }

    fn is_groupable_waiting(&self, run: &RunSummary) -> bool {
        !run.flow_name.is_empty() && run.status == RunStatus::Waiting && !self.is_answered(run)
    }

    fn waiting_group_key(&self, run: &RunSummary) -> Option<WaitingGroupKey> {
        if !self.is_groupable_waiting(run) {
            return None;
        }
        let source_root = run
            .dir
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let recorded_flow_path = self
            .extras
            .get(&run.run_id)
            .and_then(|e| e.flow_path.as_ref())
            .filter(|p| p.is_absolute())
            .cloned();
        Some(WaitingGroupKey {
            flow_name: run.flow_name.clone(),
            source_root,
            recorded_flow_path,
        })
    }

    fn cmp_waiting_newest_first(a: &RunSummary, b: &RunSummary) -> std::cmp::Ordering {
        b.updated_ms
            .cmp(&a.updated_ms)
            .then_with(|| b.started_ms.cmp(&a.started_ms))
            .then_with(|| a.run_id.cmp(&b.run_id))
    }

    fn cmp_group_newest_first(a: &RunSummary, b: &RunSummary) -> std::cmp::Ordering {
        b.started_ms
            .cmp(&a.started_ms)
            .then_with(|| b.run_id.cmp(&a.run_id))
    }

    fn build_flow_entries(&self) -> Vec<FlowGroupEntry> {
        let mut waiting_grouped: HashMap<WaitingGroupKey, Vec<usize>> = HashMap::new();
        let mut finished_grouped: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut entries: Vec<FlowGroupEntry> = Vec::new();

        for (i, run) in self.runs.iter().enumerate() {
            if !self.matches_flow_filter(run) {
                continue;
            }
            if self.flow_order == FlowOrder::Sections {
                entries.push(FlowGroupEntry {
                    rep_idx: i,
                    members: vec![i],
                    kind: FlowGroupKind::Single,
                });
            } else if self.flow_order == FlowOrder::Grouped
                && let Some(key) = self.waiting_group_key(run)
            {
                waiting_grouped.entry(key).or_default().push(i);
            } else if Self::is_groupable_finished(run) {
                finished_grouped
                    .entry(run.flow_name.as_str())
                    .or_default()
                    .push(i);
            } else {
                entries.push(FlowGroupEntry {
                    rep_idx: i,
                    members: vec![i],
                    kind: FlowGroupKind::Single,
                });
            }
        }

        for (key, mut members) in waiting_grouped {
            if members.len() >= 2 {
                members
                    .sort_by(|&a, &b| Self::cmp_waiting_newest_first(&self.runs[a], &self.runs[b]));
                let rep_idx = members[0];
                entries.push(FlowGroupEntry {
                    rep_idx,
                    members,
                    kind: FlowGroupKind::WaitingGroup(key),
                });
            } else if let Some(&idx) = members.first() {
                entries.push(FlowGroupEntry {
                    rep_idx: idx,
                    members: vec![idx],
                    kind: FlowGroupKind::Single,
                });
            }
        }

        for (flow_name, mut members) in finished_grouped {
            if members.len() >= 2 {
                members.sort_by(|&a, &b| Self::cmp_group_newest_first(&self.runs[a], &self.runs[b]));
                let rep_idx = members[0];
                entries.push(FlowGroupEntry {
                    rep_idx,
                    members,
                    kind: FlowGroupKind::FinishedGroup(flow_name.to_string()),
                });
            } else if let Some(&idx) = members.first() {
                entries.push(FlowGroupEntry {
                    rep_idx: idx,
                    members: vec![idx],
                    kind: FlowGroupKind::Single,
                });
            }
        }

        match self.flow_order {
            FlowOrder::Sections => {
                entries.sort_by(|a, b| {
                    let ra = &self.runs[a.rep_idx];
                    let rb = &self.runs[b.rep_idx];
                    rb.started_ms
                        .cmp(&ra.started_ms)
                        .then_with(|| rb.updated_ms.cmp(&ra.updated_ms))
                        .then_with(|| ra.run_id.cmp(&rb.run_id))
                });
            }
            FlowOrder::Grouped => {
                entries.sort_by(|a, b| {
                    let ra = &self.runs[a.rep_idx];
                    let rb = &self.runs[b.rep_idx];
                    let sa = match self.run_section(ra) {
                        SectionKind::WaitingForInput => 0,
                        SectionKind::Running => 1,
                        SectionKind::RecentOutcomes => 2,
                    };
                    let sb = match self.run_section(rb) {
                        SectionKind::WaitingForInput => 0,
                        SectionKind::Running => 1,
                        SectionKind::RecentOutcomes => 2,
                    };
                    sa.cmp(&sb)
                        .then_with(|| rb.updated_ms.cmp(&ra.updated_ms))
                        .then_with(|| rb.started_ms.cmp(&ra.started_ms))
                        .then_with(|| ra.run_id.cmp(&rb.run_id))
                });
            }
            FlowOrder::Recent => {
                entries.sort_by(|a, b| {
                    let ra = &self.runs[a.rep_idx];
                    let rb = &self.runs[b.rep_idx];
                    rb.updated_ms
                        .cmp(&ra.updated_ms)
                        .then_with(|| rb.started_ms.cmp(&ra.started_ms))
                        .then_with(|| ra.run_id.cmp(&rb.run_id))
                });
            }
            FlowOrder::Name => {
                entries.sort_by(|a, b| {
                    let ra = &self.runs[a.rep_idx];
                    let rb = &self.runs[b.rep_idx];
                    ra.title
                        .to_lowercase()
                        .cmp(&rb.title.to_lowercase())
                        .then_with(|| rb.updated_ms.cmp(&ra.updated_ms))
                        .then_with(|| ra.run_id.cmp(&rb.run_id))
                });
            }
        }
        entries
    }

    fn expand_entry(&self, entry: &FlowGroupEntry) -> Vec<VisibleFlowItem> {
        match &entry.kind {
            FlowGroupKind::WaitingGroup(key) => {
                let expanded = self.flow_expanded_waiting_groups.contains(key);
                let latest_updated_ms = self
                    .runs
                    .get(entry.rep_idx)
                    .map(|r| r.updated_ms)
                    .unwrap_or(0);
                let mut items = vec![VisibleFlowItem::WaitingGroup {
                    key: key.clone(),
                    count: entry.members.len(),
                    expanded,
                    latest_updated_ms,
                }];
                if expanded {
                    for &member_idx in &entry.members {
                        items.push(VisibleFlowItem::Run {
                            run_idx: member_idx,
                            group_rep: None,
                            is_child: true,
                            group_ref: Some(GroupRef::Waiting { key: key.clone() }),
                        });
                    }
                }
                items
            }
            FlowGroupKind::FinishedGroup(key) => {
                let expanded = self.flow_expanded_groups.contains(key);
                let rep_id = self
                    .runs
                    .get(entry.rep_idx)
                    .map(|r| r.run_id.clone())
                    .unwrap_or_default();
                let mut items = vec![VisibleFlowItem::Run {
                    run_idx: entry.rep_idx,
                    group_rep: Some((entry.members.len(), expanded)),
                    is_child: false,
                    group_ref: Some(GroupRef::Finished {
                        key: key.clone(),
                        rep_run_id: rep_id.clone(),
                    }),
                }];
                if expanded {
                    for &child_idx in &entry.members[1..] {
                        items.push(VisibleFlowItem::Run {
                            run_idx: child_idx,
                            group_rep: None,
                            is_child: true,
                            group_ref: Some(GroupRef::Finished {
                                key: key.clone(),
                                rep_run_id: rep_id.clone(),
                            }),
                        });
                    }
                }
                items
            }
            FlowGroupKind::Single => vec![VisibleFlowItem::Run {
                run_idx: entry.rep_idx,
                group_rep: None,
                is_child: false,
                group_ref: None,
            }],
        }
    }

    fn visible_flow_items(&self) -> Vec<VisibleFlowItem> {
        self.build_flow_entries()
            .iter()
            .flat_map(|entry| self.expand_entry(entry))
            .collect()
    }

    fn has_any_flow_group(&self) -> bool {
        self.build_flow_entries()
            .iter()
            .any(|entry| !matches!(entry.kind, FlowGroupKind::Single))
    }

    fn toggle_selected_flow_group(&mut self) -> bool {
        if self.tab != LedgerTab::Flows {
            return false;
        }
        let Some(sel) = self.flow_selection.as_ref() else {
            return false;
        };
        let items = self.visible_flow_items();
        let Some(item) = items
            .into_iter()
            .find(|it| it.selection(&self.runs).as_ref() == Some(sel))
        else {
            return false;
        };
        match item {
            VisibleFlowItem::WaitingGroup { key, .. } => {
                if self.flow_expanded_waiting_groups.contains(&key) {
                    self.flow_expanded_waiting_groups.remove(&key);
                } else {
                    self.flow_expanded_waiting_groups.insert(key);
                }
                true
            }
            VisibleFlowItem::Run {
                is_child,
                group_ref: Some(GroupRef::Finished { key, rep_run_id }),
                ..
            } => {
                if self.flow_expanded_groups.contains(&key) {
                    self.flow_expanded_groups.remove(&key);
                    if is_child {
                        self.flow_selection = Some(FlowSelection::Run(rep_run_id));
                    }
                } else {
                    self.flow_expanded_groups.insert(key);
                }
                true
            }
            VisibleFlowItem::Run {
                group_ref: Some(GroupRef::Waiting { key }),
                ..
            } => {
                if self.flow_expanded_waiting_groups.contains(&key) {
                    self.flow_expanded_waiting_groups.remove(&key);
                    self.flow_selection = Some(FlowSelection::WaitingGroup(key));
                } else {
                    self.flow_expanded_waiting_groups.insert(key);
                }
                true
            }
            VisibleFlowItem::Run {
                group_ref: None, ..
            } => false,
        }
    }

    /// Build visual rows for the Flows tab. `list_height` is used to decide whether blank rows
    /// separate sections when the list is shorter than the area.
    fn build_flow_rows(&self, list_height: usize, now_ms: i64) -> Vec<FlowListRow> {
        let entries = self.build_flow_entries();
        if entries.is_empty() {
            return Vec::new();
        }
        if self.flow_order != FlowOrder::Grouped {
            let mut out = Vec::new();
            for entry in &entries {
                for item in self.expand_entry(entry) {
                    self.push_visible_flow_item(&mut out, item, now_ms);
                }
            }
            return out;
        }

        let mut waiting = Vec::new();
        let mut running = Vec::new();
        let mut finished = Vec::new();
        for entry in entries {
            if let Some(r) = self.runs.get(entry.rep_idx) {
                match self.run_section(r) {
                    SectionKind::WaitingForInput => waiting.push(entry),
                    SectionKind::Running => running.push(entry),
                    SectionKind::RecentOutcomes => finished.push(entry),
                }
            }
        }

        let sections: Vec<(SectionKind, usize, Vec<VisibleFlowItem>)> = [
            (SectionKind::WaitingForInput, waiting),
            (SectionKind::Running, running),
            (SectionKind::RecentOutcomes, finished),
        ]
        .into_iter()
        .filter(|(_, sec_entries)| !sec_entries.is_empty())
        .map(|(kind, sec_entries)| {
            let run_count: usize = sec_entries.iter().map(|e| e.members.len()).sum();
            let visible: Vec<VisibleFlowItem> = sec_entries
                .iter()
                .flat_map(|e| self.expand_entry(e))
                .collect();
            (kind, run_count, visible)
        })
        .collect();

        let extra_rows: usize = sections
            .iter()
            .flat_map(|(_, _, items)| items.iter())
            .map(|item| self.continuation_lines_for_item(item, now_ms).len())
            .sum();
        let non_blank_rows: usize = sections
            .iter()
            .map(|(_, _, items)| 1 + items.len())
            .sum::<usize>()
            + extra_rows;
        let blank_count = sections.len().saturating_sub(1);
        let insert_blanks = non_blank_rows + blank_count <= list_height;

        let mut out = Vec::with_capacity(non_blank_rows + blank_count);
        for (i, (kind, run_count, items)) in sections.into_iter().enumerate() {
            if i > 0 && insert_blanks {
                out.push(FlowListRow::Blank);
            }
            out.push(FlowListRow::Header {
                kind,
                count: run_count,
            });
            for item in items {
                self.push_visible_flow_item(&mut out, item, now_ms);
            }
        }
        out
    }

    fn push_visible_flow_item(
        &self,
        out: &mut Vec<FlowListRow>,
        item: VisibleFlowItem,
        now_ms: i64,
    ) {
        match item {
            VisibleFlowItem::Run {
                run_idx,
                group_rep,
                is_child,
                ..
            } => {
                out.push(FlowListRow::Run {
                    idx: run_idx,
                    group_rep,
                    is_child,
                });
                self.append_continuations(out, run_idx, is_child, now_ms);
            }
            VisibleFlowItem::WaitingGroup {
                key,
                count,
                expanded,
                latest_updated_ms,
            } => {
                let continuations = self.continuation_lines_for_waiting_group(&key);
                out.push(FlowListRow::WaitingGroup {
                    key,
                    count,
                    expanded,
                    latest_updated_ms,
                });
                for (indent, prefix, text, style) in continuations {
                    out.push(FlowListRow::Continuation {
                        indent,
                        prefix,
                        text,
                        style,
                    });
                }
            }
        }
    }

    fn append_continuations(
        &self,
        out: &mut Vec<FlowListRow>,
        idx: usize,
        is_child: bool,
        now_ms: i64,
    ) {
        for (indent, prefix, text, style) in self.continuation_lines_for(idx, is_child, now_ms) {
            out.push(FlowListRow::Continuation {
                indent,
                prefix,
                text,
                style,
            });
        }
    }

    fn continuation_lines_for_item(
        &self,
        item: &VisibleFlowItem,
        now_ms: i64,
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        match item {
            VisibleFlowItem::Run {
                run_idx, is_child, ..
            } => self.continuation_lines_for(*run_idx, *is_child, now_ms),
            VisibleFlowItem::WaitingGroup { key, .. } => {
                self.continuation_lines_for_waiting_group(key)
            }
        }
    }

    fn preview_continuation_lines(
        &self,
        indent: usize,
        lines: &[InlinePreviewLine],
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        if self.last_render_width == 0 {
            return Vec::new();
        }
        let marker_w = 2;
        let wrap_w = self
            .last_render_width
            .saturating_sub(indent + marker_w)
            .max(1);
        let mut out = Vec::new();
        for line in lines {
            let style = ContinuationStyle::Preview {
                cursor: line.cursor,
                selected: line.selected,
            };
            let wrapped = if line.text.trim().is_empty() {
                vec![String::new()]
            } else if line.text.contains("  ") {
                super::wrap_display_line(&line.text, wrap_w)
            } else {
                wrap_words(&line.text, wrap_w)
            };
            for (i, seg) in wrapped.into_iter().enumerate() {
                let prefix = if i == 0 && line.cursor {
                    "▸ "
                } else if line.selected {
                    "▎ "
                } else {
                    "  "
                };
                out.push((indent, prefix, seg, style));
            }
        }
        out
    }

    fn continuation_lines_for_waiting_group(
        &self,
        key: &WaitingGroupKey,
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        let is_selected = matches!(
            self.flow_selection,
            Some(FlowSelection::WaitingGroup(ref sel_key)) if sel_key == key
        );
        if !is_selected {
            return Vec::new();
        }
        let Some(ref preview_lines) = self.inline_preview else {
            return Vec::new();
        };
        let indent = RunStatus::Waiting.glyph().width() + 1;
        self.preview_continuation_lines(indent, preview_lines)
    }

    fn continuation_lines_for(
        &self,
        idx: usize,
        is_child: bool,
        now_ms: i64,
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        let Some(run) = self.runs.get(idx) else {
            return Vec::new();
        };
        let is_selected = matches!(
            self.flow_selection,
            Some(FlowSelection::Run(ref id)) if id == &run.run_id
        );
        if self.flow_order == FlowOrder::Sections {
            let mut out = self.section_continuation_lines(run);
            if is_selected
                && self.last_render_width < 120
                && let Some(ref preview_lines) = self.inline_preview
            {
                out.extend(self.preview_continuation_lines(4, preview_lines));
            }
            return out;
        }
        if !is_selected {
            return Vec::new();
        }
        if let Some(ref preview_lines) = self.inline_preview {
            let indent = (if is_child { 2 } else { 0 }) + run.status.glyph().width() + 1;
            return self.preview_continuation_lines(indent, preview_lines);
        }
        let mut out = Vec::new();
        if run.status == RunStatus::Waiting && !self.is_answered(run) {
            let (_, indent, lines) =
                self.flow_question_lines(run, self.last_render_width, now_ms);
            out.extend(
                lines
                    .into_iter()
                    .skip(1)
                    .map(|t| (indent, "", t, ContinuationStyle::Warning)),
            );
        }
        if !self.can_show_inline_path(run, self.last_render_width, now_ms) {
            let extra = self.extras.get(&run.run_id);
            let path = format_executed_path(extra.and_then(|e| e.executed.as_deref()));
            if !path.is_empty() && self.last_render_width > 0 {
                let indent = (if is_child { 2 } else { 0 }) + run.status.glyph().width() + 1;
                let wrap_w = self.last_render_width.saturating_sub(indent).max(1);
                for line in wrap_words(&path, wrap_w) {
                    out.push((indent, "", line, ContinuationStyle::Muted));
                }
            }
        }
        out
    }

    fn section_continuation_lines(
        &self,
        run: &RunSummary,
    ) -> Vec<(usize, &'static str, String, ContinuationStyle)> {
        let extra = self.extras.get(&run.run_id);
        let answered = self.is_answered(run);
        let mut out: Vec<(usize, &'static str, String, ContinuationStyle)> = Vec::new();

        // 1. asks / error / answered
        if run.status == RunStatus::Waiting {
            if let Some(choice) = self.answered.get(&run.run_id) {
                if !choice.is_empty() {
                    out.push((
                        4,
                        "answered",
                        choice.clone(),
                        ContinuationStyle::SectionField(SectionValueStyle::Muted),
                    ));
                }
            } else if let Some(q) = extra
                .and_then(|e| e.question.as_deref())
                .filter(|s| !s.is_empty())
                .or_else(|| run.waiting_on.as_deref().filter(|s| !s.is_empty()))
            {
                out.push((
                    4,
                    "asks",
                    q.to_string(),
                    ContinuationStyle::SectionField(SectionValueStyle::Warning),
                ));
            }
        } else if matches!(run.status, RunStatus::Failed | RunStatus::TimedOut)
            && let Some(err) = run
                .error
                .as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| run.status_detail.as_deref().filter(|s| !s.is_empty()))
        {
            out.push((
                4,
                "error",
                err.to_string(),
                ContinuationStyle::SectionField(SectionValueStyle::Error),
            ));
        }

        // 2. title (only when different from flow_name)
        if !run.title.is_empty() && run.title != run.flow_name {
            out.push((
                4,
                "title",
                run.title.clone(),
                ContinuationStyle::SectionField(SectionValueStyle::Primary),
            ));
        }

        // 3. at (waiting or current node, plus step counts from rail)
        let node = run
            .waiting_on
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| run.current_node.as_deref().filter(|s| !s.is_empty()));
        let steps = extra.filter(|e| !e.rail.is_empty()).map(|e| {
            let total = e.rail.len();
            let ran = e
                .rail
                .iter()
                .filter(|&&ns| {
                    matches!(ns, NodeState::Done(_)) || (answered && ns == NodeState::Waiting)
                })
                .count();
            format!("{ran} of {total} steps run")
        });
        let at_value = match (node, steps) {
            (Some(n), Some(s)) => Some(format!("{n} · {s}")),
            (Some(n), None) => Some(n.to_string()),
            (None, Some(s)) => Some(s),
            (None, None) => None,
        };
        if let Some(at_val) = at_value {
            out.push((
                4,
                "at",
                at_val,
                ContinuationStyle::SectionField(SectionValueStyle::Muted),
            ));
        }

        // 4. agent
        if let Some(agents) = extra
            .map(|e| e.agents.as_str())
            .filter(|s| !s.is_empty())
        {
            out.push((
                4,
                "agent",
                agents.to_string(),
                ContinuationStyle::SectionField(SectionValueStyle::Muted),
            ));
        }

        // 5. started
        let start_time = fmt_started(run.started_ms);
        if !start_time.is_empty() {
            let dur_ms = run
                .finished_ms
                .unwrap_or(run.updated_ms)
                .saturating_sub(run.started_ms)
                .max(0) as u64;
            out.push((
                4,
                "started",
                format!("{start_time} · ran {}", fmt_duration(dur_ms)),
                ContinuationStyle::SectionField(SectionValueStyle::Muted),
            ));
        }

        // 6. flow
        if let Some(flow_file) = extra
            .and_then(|e| e.flow_path.as_deref())
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
        {
            out.push((
                4,
                "flow",
                flow_file.to_string(),
                ContinuationStyle::SectionField(SectionValueStyle::Muted),
            ));
        }

        // 7. run
        if !run.run_id.is_empty() {
            out.push((
                4,
                "run",
                run.run_id.clone(),
                ContinuationStyle::SectionField(SectionValueStyle::Muted),
            ));
        }

        out.truncate(7);
        out
    }

    fn filtered_session_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = self
            .sessions
            .iter()
            .enumerate()
            .filter_map(|(i, s)| self.matches_session_filter(s).then_some(i))
            .collect();

        match self.session_order {
            SessionOrder::Recent => {
                indices.sort_by(|&a, &b| {
                    let sa = &self.sessions[a];
                    let sb = &self.sessions[b];
                    sb.last_used_ms
                        .cmp(&sa.last_used_ms)
                        .then_with(|| sb.created_ms.cmp(&sa.created_ms))
                        .then_with(|| sa.record_id.cmp(&sb.record_id))
                });
            }
            SessionOrder::Name => {
                indices.sort_by(|&a, &b| {
                    let sa = &self.sessions[a];
                    let sb = &self.sessions[b];
                    sa.title
                        .to_lowercase()
                        .cmp(&sb.title.to_lowercase())
                        .then_with(|| sb.last_used_ms.cmp(&sa.last_used_ms))
                        .then_with(|| sa.record_id.cmp(&sb.record_id))
                });
            }
        }
        indices
    }

    fn reconcile_flow_selection(&mut self) {
        let entries = self.build_flow_entries();
        if entries.is_empty() {
            self.flow_selection = None;
            self.flow_scroll = 0;
            return;
        }
        match self.flow_selection.clone() {
            Some(FlowSelection::Run(cur_id)) => {
                for entry in &entries {
                    if entry
                        .members
                        .iter()
                        .any(|&idx| self.runs.get(idx).map(|r| &r.run_id) == Some(&cur_id))
                    {
                        match &entry.kind {
                            FlowGroupKind::FinishedGroup(key)
                                if self.runs.get(entry.rep_idx).map(|r| &r.run_id)
                                    != Some(&cur_id) =>
                            {
                                self.flow_expanded_groups.insert(key.clone());
                            }
                            FlowGroupKind::WaitingGroup(key) => {
                                self.flow_expanded_waiting_groups.insert(key.clone());
                            }
                            _ => {}
                        }
                        return;
                    }
                }
            }
            Some(FlowSelection::WaitingGroup(ref cur_key)) => {
                if entries.iter().any(|e| {
                    matches!(&e.kind, FlowGroupKind::WaitingGroup(k) if k == cur_key)
                }) {
                    return;
                }
                if let Some(entry) = entries.iter().find(|e| {
                    self.runs
                        .get(e.rep_idx)
                        .is_some_and(|r| self.waiting_group_key(r).as_ref() == Some(cur_key))
                }) && let Some(r) = self.runs.get(entry.rep_idx)
                {
                    self.flow_selection = Some(FlowSelection::Run(r.run_id.clone()));
                    return;
                }
            }
            None => {}
        }
        if let Some(first) = entries.first() {
            self.flow_selection = match &first.kind {
                FlowGroupKind::WaitingGroup(key) => Some(FlowSelection::WaitingGroup(key.clone())),
                FlowGroupKind::FinishedGroup(_) | FlowGroupKind::Single => self
                    .runs
                    .get(first.rep_idx)
                    .map(|r| FlowSelection::Run(r.run_id.clone())),
            };
        }
    }

    fn reconcile_session_selection(&mut self) {
        let indices = self.filtered_session_indices();
        if indices.is_empty() {
            self.session_selected_id = None;
            self.session_scroll = 0;
            return;
        }
        if let Some(ref cur_id) = self.session_selected_id
            && indices
                .iter()
                .any(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(cur_id))
        {
            return;
        }
        if let Some(&first_idx) = indices.first()
            && let Some(s) = self.sessions.get(first_idx)
        {
            self.session_selected_id = Some(s.record_id.clone());
        }
    }

    fn move_selection(&mut self, delta: isize) -> bool {
        match self.tab {
            LedgerTab::Flows => {
                let items = self.visible_flow_items();
                if items.is_empty() {
                    return false;
                }
                let cur_pos = self
                    .flow_selection
                    .as_ref()
                    .and_then(|sel| {
                        items
                            .iter()
                            .position(|it| it.selection(&self.runs).as_ref() == Some(sel))
                    })
                    .unwrap_or(0);
                let max_pos = items.len().saturating_sub(1);
                let new_pos = (cur_pos as isize + delta).clamp(0, max_pos as isize) as usize;
                let new_sel = items[new_pos].selection(&self.runs);
                if new_sel != self.flow_selection {
                    self.flow_selection = new_sel;
                    true
                } else {
                    false
                }
            }
            LedgerTab::Sessions => {
                let indices = self.filtered_session_indices();
                if indices.is_empty() {
                    return false;
                }
                let cur_pos = self
                    .session_selected_id
                    .as_ref()
                    .and_then(|id| {
                        indices
                            .iter()
                            .position(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(id))
                    })
                    .unwrap_or(0);
                let max_pos = indices.len().saturating_sub(1);
                let new_pos = (cur_pos as isize + delta).clamp(0, max_pos as isize) as usize;
                let new_id = self
                    .sessions
                    .get(indices[new_pos])
                    .map(|s| s.record_id.clone());
                if new_id != self.session_selected_id {
                    self.session_selected_id = new_id;
                    true
                } else {
                    false
                }
            }
        }
    }

    fn jump_start(&mut self) -> bool {
        match self.tab {
            LedgerTab::Flows => {
                let items = self.visible_flow_items();
                let first_sel = items.first().and_then(|it| it.selection(&self.runs));
                if first_sel.is_some() && first_sel != self.flow_selection {
                    self.flow_selection = first_sel;
                    true
                } else {
                    false
                }
            }
            LedgerTab::Sessions => {
                let indices = self.filtered_session_indices();
                let first_id = indices
                    .first()
                    .and_then(|&i| self.sessions.get(i))
                    .map(|s| s.record_id.clone());
                if first_id.is_some() && first_id != self.session_selected_id {
                    self.session_selected_id = first_id;
                    true
                } else {
                    false
                }
            }
        }
    }

    fn jump_end(&mut self) -> bool {
        match self.tab {
            LedgerTab::Flows => {
                let items = self.visible_flow_items();
                let last_sel = items.last().and_then(|it| it.selection(&self.runs));
                if last_sel.is_some() && last_sel != self.flow_selection {
                    self.flow_selection = last_sel;
                    true
                } else {
                    false
                }
            }
            LedgerTab::Sessions => {
                let indices = self.filtered_session_indices();
                let last_id = indices
                    .last()
                    .and_then(|&i| self.sessions.get(i))
                    .map(|s| s.record_id.clone());
                if last_id.is_some() && last_id != self.session_selected_id {
                    self.session_selected_id = last_id;
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn scroll(&mut self, delta: isize) -> bool {
        self.move_selection(delta)
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> LedgerOutcome {
        if key.kind == KeyEventKind::Release {
            return LedgerOutcome::Unchanged;
        }

        if self.filter_open {
            return self.handle_filter_key(key);
        }

        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let half_page = (self.last_render_height.saturating_sub(1) / 2).max(1) as isize;

        match key.code {
            KeyCode::Char('u') if ctrl => {
                if self.move_selection(-half_page) {
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Unchanged
                }
            }
            KeyCode::Char('d') if ctrl => {
                if self.move_selection(half_page) {
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Unchanged
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.move_selection(1) {
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Unchanged
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if self.move_selection(-1) {
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Unchanged
                }
            }
            KeyCode::PageDown => {
                if self.move_selection(half_page) {
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Unchanged
                }
            }
            KeyCode::PageUp => {
                if self.move_selection(-half_page) {
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Unchanged
                }
            }
            KeyCode::Home | KeyCode::Char('g') => {
                if self.jump_start() {
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Unchanged
                }
            }
            KeyCode::End | KeyCode::Char('G') => {
                if self.jump_end() {
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Unchanged
                }
            }
            KeyCode::Tab
            | KeyCode::BackTab
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Char('h')
            | KeyCode::Char('l') => {
                self.tab = match self.tab {
                    LedgerTab::Flows => LedgerTab::Sessions,
                    LedgerTab::Sessions => LedgerTab::Flows,
                };
                match self.tab {
                    LedgerTab::Flows => self.reconcile_flow_selection(),
                    LedgerTab::Sessions => self.reconcile_session_selection(),
                }
                LedgerOutcome::Changed
            }
            KeyCode::Char('/') => {
                self.filter_open = true;
                LedgerOutcome::Changed
            }
            KeyCode::Char('a') => {
                match self.tab {
                    LedgerTab::Flows => {
                        self.flow_active_only = !self.flow_active_only;
                        self.reconcile_flow_selection();
                    }
                    LedgerTab::Sessions => {
                        self.session_active_only = !self.session_active_only;
                        self.reconcile_session_selection();
                    }
                }
                LedgerOutcome::Changed
            }
            KeyCode::Char('H') if self.tab == LedgerTab::Flows => {
                self.show_hidden = !self.show_hidden;
                self.flow_scroll = 0;
                self.reconcile_flow_selection();
                LedgerOutcome::Changed
            }
            KeyCode::Char('x') if self.tab == LedgerTab::Flows => {
                let collapsed_group = self.selected_run_is_finished_group();
                self.selected_run()
                    .filter(|run| !collapsed_group && self.can_hide(run))
                    .map_or(LedgerOutcome::Unchanged, |run| {
                        LedgerOutcome::SetRunHidden {
                            id: run.run_id.clone(),
                            hidden: !self.show_hidden,
                        }
                    })
            }
            KeyCode::Char('c') if self.tab == LedgerTab::Flows && !ctrl => {
                self.flow_columns = !self.flow_columns;
                LedgerOutcome::Changed
            }
            KeyCode::Char('s') => {
                match self.tab {
                    LedgerTab::Flows => {
                        self.flow_order = self.flow_order.next();
                        self.reconcile_flow_selection();
                    }
                    LedgerTab::Sessions => {
                        self.session_order = self.session_order.next();
                        self.reconcile_session_selection();
                    }
                }
                LedgerOutcome::Changed
            }
            KeyCode::Char(' ') => {
                if self.toggle_selected_flow_group() {
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Unchanged
                }
            }
            KeyCode::Enter => match self.tab {
                LedgerTab::Flows => {
                    if let Some(FlowSelection::WaitingGroup(key)) = self.flow_selection.clone() {
                        if self.flow_expanded_waiting_groups.insert(key) {
                            LedgerOutcome::Changed
                        } else {
                            LedgerOutcome::Unchanged
                        }
                    } else if let Some(run) = self.selected_run() {
                        LedgerOutcome::OpenRun(run.dir.clone())
                    } else {
                        LedgerOutcome::Unchanged
                    }
                }
                LedgerTab::Sessions => {
                    if let Some(sess) = self.selected_session() {
                        LedgerOutcome::OpenSession(sess.clone())
                    } else {
                        LedgerOutcome::Unchanged
                    }
                }
            },
            KeyCode::Char('y') => match self.tab {
                LedgerTab::Flows => {
                    if let Some(run) = self.selected_run() {
                        LedgerOutcome::Copy(format!("/open {}", run.run_id))
                    } else {
                        LedgerOutcome::Unchanged
                    }
                }
                LedgerTab::Sessions => {
                    if let Some(sess) = self.selected_session() {
                        LedgerOutcome::Copy(sess.record_id.clone())
                    } else {
                        LedgerOutcome::Unchanged
                    }
                }
            },
            KeyCode::Char('R') => LedgerOutcome::Rescan,
            KeyCode::Esc => {
                if !self.active_filter().is_empty() {
                    self.active_filter_mut().clear();
                    match self.tab {
                        LedgerTab::Flows => self.reconcile_flow_selection(),
                        LedgerTab::Sessions => self.reconcile_session_selection(),
                    }
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Close
                }
            }
            _ => LedgerOutcome::Unchanged,
        }
    }

    fn handle_filter_key(&mut self, key: &KeyEvent) -> LedgerOutcome {
        match key.code {
            KeyCode::Enter => {
                self.filter_open = false;
                LedgerOutcome::Changed
            }
            KeyCode::Esc => {
                self.filter_open = false;
                self.active_filter_mut().clear();
                match self.tab {
                    LedgerTab::Flows => self.reconcile_flow_selection(),
                    LedgerTab::Sessions => self.reconcile_session_selection(),
                }
                LedgerOutcome::Changed
            }
            KeyCode::Backspace => {
                self.active_filter_mut().pop();
                match self.tab {
                    LedgerTab::Flows => self.reconcile_flow_selection(),
                    LedgerTab::Sessions => self.reconcile_session_selection(),
                }
                LedgerOutcome::Changed
            }
            KeyCode::Char(c) => {
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT)
                {
                    self.active_filter_mut().push(c);
                    match self.tab {
                        LedgerTab::Flows => self.reconcile_flow_selection(),
                        LedgerTab::Sessions => self.reconcile_session_selection(),
                    }
                    LedgerOutcome::Changed
                } else {
                    LedgerOutcome::Unchanged
                }
            }
            _ => LedgerOutcome::Unchanged,
        }
    }

    fn selected_session(&self) -> Option<&SessionSummary> {
        if self.tab != LedgerTab::Sessions {
            return None;
        }
        let id = self.session_selected_id.as_deref()?;
        let indices = self.filtered_session_indices();
        indices
            .into_iter()
            .find_map(|idx| self.sessions.get(idx).filter(|s| s.record_id == id))
    }

    pub fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        if area.width == 0 || area.height == 0 {
            return;
        }
        self.last_render_height = area.height as usize;
        self.last_render_width = area.width as usize;

        // Row 0: Tab header
        let list_area = Rect {
            x: area.x,
            y: area.y.saturating_add(1),
            width: area.width,
            height: area.height.saturating_sub(1),
        };

        let overflow_counter = self.compute_overflow_counter(list_area.height as usize, now_ms);
        self.render_tab_row(
            buf,
            Rect {
                x: area.x,
                y: area.y,
                width: area.width,
                height: 1,
            },
            theme,
            overflow_counter.as_deref(),
        );

        if list_area.height == 0 {
            return;
        }

        match self.tab {
            LedgerTab::Flows => self.render_flows(buf, list_area, theme, now_ms),
            LedgerTab::Sessions => self.render_sessions(buf, list_area, theme, now_ms),
        }
    }

    fn compute_overflow_counter(&self, list_height: usize, now_ms: i64) -> Option<String> {
        if list_height == 0 {
            return None;
        }
        match self.tab {
            LedgerTab::Flows => {
                let rows = self.build_flow_rows(list_height, now_ms);
                if rows.len() <= list_height {
                    return None;
                }
                let items = self.visible_flow_items();
                let total = items.len();
                if total == 0 {
                    return None;
                }
                let pos = self
                    .flow_selection
                    .as_ref()
                    .and_then(|sel| {
                        items
                            .iter()
                            .position(|it| it.selection(&self.runs).as_ref() == Some(sel))
                    })
                    .unwrap_or(0)
                    + 1;
                Some(format!("{pos}/{total}"))
            }
            LedgerTab::Sessions => {
                let indices = self.filtered_session_indices();
                // 1 header row + indices.len() rows
                let total_rows = if indices.is_empty() {
                    0
                } else {
                    1 + indices.len()
                };
                if total_rows <= list_height {
                    return None;
                }
                let total = indices.len();
                let pos = self
                    .session_selected_id
                    .as_ref()
                    .and_then(|id| {
                        indices
                            .iter()
                            .position(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(id))
                    })
                    .unwrap_or(0)
                    + 1;
                Some(format!("{pos}/{total}"))
            }
        }
    }

    fn render_tab_row(
        &self,
        buf: &mut Buffer,
        row: Rect,
        theme: &Theme,
        overflow_counter: Option<&str>,
    ) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }

        let sess_count = self.sessions.len();

        let flows_style = if self.tab == LedgerTab::Flows {
            Style::default()
                .fg(theme.accent_assistant)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.gray)
        };
        let sess_style = if self.tab == LedgerTab::Sessions {
            Style::default()
                .fg(theme.accent_assistant)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.gray)
        };
        let sep_style = Style::default().fg(theme.gray_dim);

        let left_flows = if self.tab == LedgerTab::Flows && self.show_hidden {
            " Hidden runs "
        } else {
            " Runs "
        };
        let left_sep = "│";
        let left_sess = format!(" Agent Turns {sess_count} ");
        let left_width = left_flows.width() + left_sep.width() + left_sess.width();

        let left_line = Line::from(vec![
            Span::styled(left_flows, flows_style),
            Span::styled(left_sep, sep_style),
            Span::styled(left_sess, sess_style),
        ]);
        buf.set_line(row.x, row.y, &left_line, row.width);

        // Build right-aligned components:
        // Summary, Filter/active, [order], overflow_counter
        // Drop order when overlapping tabs: [order], then filter text, then summary.
        let summary_spans =
            if self.tab == LedgerTab::Flows && self.flow_order == FlowOrder::Sections {
                Vec::new()
            } else {
                self.build_summary_spans(theme)
            };
        let filter_spans = self.build_filter_spans(theme);
        let order_label = match self.tab {
            LedgerTab::Flows => self.flow_order.label(),
            LedgerTab::Sessions => self.session_order.label(),
        };
        let order_spans = vec![Span::styled(
            format!("[{order_label}]"),
            Style::default().fg(theme.gray_dim),
        )];
        let counter_spans: Vec<Span<'static>> = overflow_counter
            .map(|c| vec![Span::styled(c.to_string(), Style::default().fg(theme.gray))])
            .unwrap_or_default();

        // Try combinations in priority order:
        // 1. summary + filter + order + counter
        // 2. summary + filter + counter (drop [order])
        // 3. summary + counter (drop filter)
        // 4. counter only (drop summary)
        let candidates: [&[&Vec<Span<'static>>]; 4] = [
            &[&summary_spans, &filter_spans, &order_spans, &counter_spans],
            &[&summary_spans, &filter_spans, &counter_spans],
            &[&summary_spans, &counter_spans],
            &[&counter_spans],
        ];

        let avail = w.saturating_sub(left_width + 1);
        for group in candidates {
            let joined = join_span_groups(group, theme);
            let jw: usize = joined.iter().map(|s| s.content.width()).sum();
            if jw > 0 && jw <= avail {
                let rx = row.x.saturating_add((w - jw) as u16);
                let line = Line::from(joined);
                buf.set_line(rx, row.y, &line, jw as u16);
                break;
            }
        }
    }

    fn build_summary_spans(&self, theme: &Theme) -> Vec<Span<'static>> {
        let waiting = self
            .runs
            .iter()
            .filter(|r| r.status == RunStatus::Waiting && !self.is_answered(r))
            .count();
        let running = self
            .runs
            .iter()
            .filter(|r| r.status == RunStatus::Running && !self.is_stalled(r))
            .count();

        let mut spans = Vec::new();
        if waiting > 0 {
            spans.push(Span::styled(
                format!("{waiting} needs you"),
                Style::default().fg(theme.warning),
            ));
        }
        if running > 0 {
            if !spans.is_empty() {
                spans.push(Span::styled(" · ", Style::default().fg(theme.gray_dim)));
            }
            spans.push(Span::styled(
                format!("{running} running"),
                Style::default().fg(theme.accent_running),
            ));
        }
        spans
    }

    fn build_filter_spans(&self, theme: &Theme) -> Vec<Span<'static>> {
        let mut spans = Vec::new();
        let filter = self.active_filter();
        if self.filter_open || !filter.is_empty() {
            let text = if self.filter_open {
                format!("/{filter}▏")
            } else {
                format!("/{filter}")
            };
            spans.push(Span::styled(text, Style::default().fg(theme.command)));
        }
        let active_only = match self.tab {
            LedgerTab::Flows => self.flow_active_only,
            LedgerTab::Sessions => self.session_active_only,
        };
        if active_only && !(self.tab == LedgerTab::Flows && self.show_hidden) {
            if !spans.is_empty() {
                spans.push(Span::raw(" "));
            }
            spans.push(Span::styled(
                "active",
                Style::default().fg(theme.accent_running),
            ));
        }
        spans
    }

    fn render_flows(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        let list_h = area.height as usize;
        let rows = self.build_flow_rows(list_h, now_ms);

        if rows.is_empty() {
            let msg = if self.show_hidden {
                "No matching hidden runs · H back"
            } else if !self.flow_filter.is_empty() || self.flow_active_only {
                "No matching flow runs"
            } else {
                "No acpx flow runs found"
            };
            render_empty_centered(buf, area, msg, theme);
            return;
        }

        // Find visual row index of the selected run or waiting group
        let selected_visual_idx = self.flow_selection.as_ref().and_then(|sel| {
            rows.iter().position(|row| match (row, sel) {
                (FlowListRow::Run { idx, .. }, FlowSelection::Run(sel_id)) => {
                    self.runs.get(*idx).map(|r| &r.run_id) == Some(sel_id)
                }
                (
                    FlowListRow::WaitingGroup { key, .. },
                    FlowSelection::WaitingGroup(sel_key),
                ) => key == sel_key,
                _ => false,
            })
        });

        // Adjust scroll to keep selection (and any focused inline preview cursor) visible.
        if let Some(sel_v) = selected_visual_idx {
            let mut sel_end = sel_v + 1;
            let mut cursor_range: Option<(usize, usize)> = None;
            while let Some(FlowListRow::Continuation { style, .. }) = rows.get(sel_end) {
                if matches!(style, ContinuationStyle::Preview { cursor: true, .. }) {
                    cursor_range = match cursor_range {
                        None => Some((sel_end, sel_end + 1)),
                        Some((start, _)) => Some((start, sel_end + 1)),
                    };
                }
                sel_end += 1;
            }
            let sel_h = sel_end - sel_v;
            if let Some((cur_start, cur_end)) = cursor_range {
                if sel_h <= list_h {
                    if sel_v < self.flow_scroll {
                        self.flow_scroll = sel_v;
                        if sel_v > 0
                            && matches!(rows.get(sel_v - 1), Some(FlowListRow::Header { .. }))
                            && list_h > sel_h
                        {
                            self.flow_scroll = sel_v - 1;
                        }
                    } else if sel_end > self.flow_scroll + list_h {
                        self.flow_scroll = sel_end.saturating_sub(list_h).min(sel_v);
                    }
                } else if cur_start < self.flow_scroll {
                    self.flow_scroll = cur_start;
                } else if cur_end > self.flow_scroll + list_h {
                    self.flow_scroll = cur_end.saturating_sub(list_h).min(cur_start);
                }
            } else if sel_v < self.flow_scroll {
                self.flow_scroll = sel_v;
                // If the row right above `sel_v` is a section header, show it too when possible
                if sel_v > 0
                    && matches!(rows.get(sel_v - 1), Some(FlowListRow::Header { .. }))
                    && list_h > sel_h
                {
                    self.flow_scroll = sel_v - 1;
                }
            } else if sel_end > self.flow_scroll + list_h {
                self.flow_scroll = sel_end.saturating_sub(list_h).min(sel_v);
            }
        }
        let max_scroll = rows.len().saturating_sub(list_h);
        if self.flow_scroll > max_scroll {
            self.flow_scroll = max_scroll;
        }

        for (line_offset, row) in rows
            .iter()
            .skip(self.flow_scroll)
            .take(list_h)
            .enumerate()
        {
            let y = area.y.saturating_add(line_offset as u16);
            let row_rect = Rect {
                x: area.x,
                y,
                width: area.width,
                height: 1,
            };
            match row {
                FlowListRow::Blank => {}
                FlowListRow::Header { kind, count } => {
                    self.render_section_header(buf, row_rect, *kind, *count, theme);
                }
                FlowListRow::Run {
                    idx,
                    group_rep,
                    is_child,
                } => {
                    if let Some(run) = self.runs.get(*idx) {
                        let is_selected = matches!(
                            self.flow_selection,
                            Some(FlowSelection::Run(ref id)) if id == &run.run_id
                        );
                        self.render_flow_row(
                            buf,
                            row_rect,
                            run,
                            *group_rep,
                            *is_child,
                            is_selected,
                            theme,
                            now_ms,
                        );
                    }
                }
                FlowListRow::WaitingGroup {
                    key,
                    count,
                    expanded,
                    latest_updated_ms,
                } => {
                    let is_selected = matches!(
                        self.flow_selection,
                        Some(FlowSelection::WaitingGroup(ref sel_key)) if sel_key == key
                    );
                    self.render_waiting_group_row(
                        buf,
                        row_rect,
                        key,
                        *count,
                        *expanded,
                        *latest_updated_ms,
                        is_selected,
                        theme,
                        now_ms,
                    );
                }
                FlowListRow::Continuation {
                    indent,
                    prefix,
                    text,
                    style,
                } => {
                    if !matches!(style, ContinuationStyle::SectionField(_)) {
                        buf.set_style(row_rect, Style::default().bg(theme.bg_highlight));
                    }
                    match style {
                        ContinuationStyle::Warning => {
                            let content = format!("{}{}", " ".repeat(*indent), text);
                            let line = Line::from(Span::styled(
                                truncate_str(&content, row_rect.width as usize),
                                Style::default()
                                    .fg(theme.warning)
                                    .add_modifier(Modifier::BOLD),
                            ));
                            buf.set_line(row_rect.x, row_rect.y, &line, row_rect.width);
                        }
                        ContinuationStyle::Muted => {
                            let content = format!("{}{}", " ".repeat(*indent), text);
                            let line = Line::from(Span::styled(
                                truncate_str(&content, row_rect.width as usize),
                                Style::default()
                                    .fg(theme.gray)
                                    .add_modifier(Modifier::BOLD),
                            ));
                            buf.set_line(row_rect.x, row_rect.y, &line, row_rect.width);
                        }
                        ContinuationStyle::Preview { cursor, selected } => {
                            let w = row_rect.width as usize;
                            let pad_str = " ".repeat((*indent).min(w));
                            let rem_after_pad = w.saturating_sub(pad_str.width());
                            let prefix_cut = truncate_str(prefix, rem_after_pad);
                            let rem_after_prefix =
                                rem_after_pad.saturating_sub(prefix_cut.width());
                            let text_cut = truncate_str(text, rem_after_prefix);

                            let prefix_style = if *cursor && *selected {
                                Style::default()
                                    .fg(theme.command)
                                    .add_modifier(Modifier::BOLD)
                            } else if *cursor {
                                Style::default()
                                    .fg(theme.accent_assistant)
                                    .add_modifier(Modifier::BOLD)
                            } else if *selected {
                                Style::default()
                                    .fg(theme.command)
                                    .add_modifier(Modifier::BOLD)
                            } else {
                                Style::default().fg(theme.gray_dim)
                            };

                            let text_style = if *cursor && *selected {
                                Style::default()
                                    .fg(theme.text_primary)
                                    .add_modifier(Modifier::BOLD | Modifier::REVERSED)
                            } else if *cursor {
                                Style::default()
                                    .fg(theme.text_primary)
                                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                            } else if *selected {
                                Style::default()
                                    .fg(theme.text_primary)
                                    .add_modifier(Modifier::REVERSED)
                            } else {
                                Style::default().fg(theme.gray)
                            };

                            let line = Line::from(vec![
                                Span::raw(pad_str),
                                Span::styled(prefix_cut, prefix_style),
                                Span::styled(text_cut, text_style),
                            ]);
                            buf.set_line(row_rect.x, row_rect.y, &line, row_rect.width);
                        }
                        ContinuationStyle::SectionField(val_style) => {
                            let w = row_rect.width as usize;
                            let pad_str = " ".repeat((*indent).min(w));
                            let label_col = format!("{} ", pad_right(prefix, 8));
                            let rem_after_pad = w.saturating_sub(pad_str.width());
                            let label_cut = truncate_str(&label_col, rem_after_pad);
                            let rem_after_label =
                                rem_after_pad.saturating_sub(label_cut.width());
                            let val_cut = truncate_with_ellipsis(text, rem_after_label);

                            let val_color = match val_style {
                                SectionValueStyle::Primary => theme.text_primary,
                                SectionValueStyle::Warning => theme.warning,
                                SectionValueStyle::Error => theme.accent_error,
                                SectionValueStyle::Muted => theme.gray,
                            };

                            let line = Line::from(vec![
                                Span::raw(pad_str),
                                Span::styled(label_cut, Style::default().fg(theme.gray_dim)),
                                Span::styled(val_cut, Style::default().fg(val_color)),
                            ]);
                            buf.set_line(row_rect.x, row_rect.y, &line, row_rect.width);
                        }
                    }
                }
            }
        }
    }

    fn render_section_header(
        &self,
        buf: &mut Buffer,
        row: Rect,
        kind: SectionKind,
        count: usize,
        theme: &Theme,
    ) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }
        let label = format!("{} {} ", kind.label(), count);
        let label_cut = truncate_str(&label, w);
        let lw = label_cut.width();
        let rule_len = w.saturating_sub(lw);
        let rule = "─".repeat(rule_len);

        let line = Line::from(vec![
            Span::styled(
                label_cut,
                Style::default()
                    .fg(kind.color(theme))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(rule, Style::default().fg(theme.gray_dim)),
        ]);
        buf.set_line(row.x, row.y, &line, row.width);
    }

    fn rail_column_width_for(&self, run_id: &str, show_rail: bool, show_rail_count: bool) -> usize {
        if !show_rail {
            return 0;
        }
        let extra = self.extras.get(run_id);
        let marks_w = extra
            .map(|e| e.rail.len().min(RAIL_MARKS_CAP))
            .unwrap_or(0);
        if !show_rail_count {
            return marks_w;
        }
        let count_w = executed_count_label(extra.and_then(|e| e.executed.as_deref())).width();
        if marks_w > 0 {
            marks_w + 1 + count_w
        } else {
            count_w
        }
    }

    fn widest_rail_column(&self, show_rail: bool, show_rail_count: bool) -> usize {
        if !show_rail {
            return 0;
        }
        self.runs
            .iter()
            .map(|r| self.rail_column_width_for(&r.run_id, show_rail, show_rail_count))
            .max()
            .unwrap_or(0)
    }

    fn flow_row_base_flex_budget(&self, run: &RunSummary, w: usize, now_ms: i64) -> usize {
        let extra = self.extras.get(&run.run_id);
        let stalled = extra.map(|e| e.stalled).unwrap_or(false);
        let show_rail = w >= 48;
        let show_age = w >= 64;
        let show_rail_count = w >= 80;
        let show_duration = w >= 96;
        let show_agents = w >= 120;

        let rail_width = self.widest_rail_column(show_rail, show_rail_count);
        let agents_w = if show_agents {
            extra
                .map(|e| e.agents.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| 1 + truncate_str(s, 26).width())
                .unwrap_or(0)
        } else {
            0
        };
        let age_w = if show_age {
            1 + fmt_age(now_ms.saturating_sub(run.updated_ms)).width()
        } else {
            0
        };
        let dur_w = if show_duration {
            let end_ms = if run.status.is_live() && !stalled {
                now_ms
            } else {
                run.finished_ms.unwrap_or(run.updated_ms)
            };
            let dur_ms = (end_ms - run.started_ms).max(0) as u64;
            1 + fmt_duration(dur_ms).width()
        } else {
            0
        };

        let glyph = if stalled { "⊘" } else { run.status.glyph() };
        let prefix_w = glyph.width() + 1;
        let rail_col_w = if rail_width > 0 { 1 + rail_width } else { 0 };
        let fixed_w = prefix_w + rail_col_w + agents_w + age_w + dur_w;
        w.saturating_sub(fixed_w)
    }

    fn can_show_inline_path(&self, run: &RunSummary, w: usize, now_ms: i64) -> bool {
        if w < 120 {
            return false;
        }
        let extra = self.extras.get(&run.run_id);
        let path = format_executed_path(extra.and_then(|e| e.executed.as_deref()));
        if path.is_empty() {
            return false;
        }
        self.flow_row_base_flex_budget(run, w, now_ms) > 17
    }

    #[allow(clippy::too_many_arguments)]
    fn render_flow_row(
        &self,
        buf: &mut Buffer,
        row: Rect,
        run: &RunSummary,
        group_rep: Option<(usize, bool)>,
        is_child: bool,
        selected: bool,
        theme: &Theme,
        now_ms: i64,
    ) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }

        let base_mod = if selected {
            Modifier::BOLD
        } else {
            Modifier::empty()
        };
        if selected {
            buf.set_style(row, Style::default().bg(theme.bg_highlight));
        }

        let extra = self.extras.get(&run.run_id);
        let stalled = extra.map(|e| e.stalled).unwrap_or(false);
        let answered = self.is_answered(run);

        // Status glyph
        let (glyph, glyph_color) = if stalled {
            ("⊘", theme.gray)
        } else if answered {
            (RunStatus::Completed.glyph(), theme.accent_success)
        } else {
            let c = match run.status {
                RunStatus::Running => theme.accent_running,
                RunStatus::Waiting => theme.warning,
                RunStatus::Completed => theme.accent_success,
                RunStatus::Failed | RunStatus::TimedOut => theme.accent_error,
                RunStatus::Unknown => theme.gray_dim,
            };
            (run.status.glyph(), c)
        };

        if !self.shows_flow_columns() {
            self.render_section_flow_header(
                buf,
                row,
                run,
                glyph,
                glyph_color,
                stalled,
                answered,
                base_mod,
                theme,
                now_ms,
            );
            return;
        }

        // Optional right/middle columns dropped by width thresholds:
        // path & agents below 120, duration below 96, step count below 80, age below 64, rail below 48.
        let show_rail = w >= 48;
        let show_age = w >= 64;
        let show_rail_count = w >= 80;
        let show_duration = w >= 96;
        let show_agents = w >= 120;
        let show_inline_path = w >= 120;

        // Build rail + executed count spans
        let mut rail_spans: Vec<Span<'static>> = Vec::new();
        let mut rail_width: usize = 0;
        if show_rail {
            if let Some(ex) = extra
                && !ex.rail.is_empty()
            {
                // An answered gate is done, so the ticks read the same state.
                let rail: Vec<NodeState> = ex
                    .rail
                    .iter()
                    .map(|&ns| {
                        if answered && ns == NodeState::Waiting {
                            NodeState::Done(Outcome::Ok)
                        } else {
                            ns
                        }
                    })
                    .collect();
                for &ns in rail.iter().take(RAIL_MARKS_CAP) {
                    let g = ns.glyph();
                    let color = match ns {
                        NodeState::Running => theme.accent_running,
                        NodeState::Waiting => theme.warning,
                        NodeState::Done(Outcome::Ok) => theme.accent_success,
                        NodeState::Done(Outcome::Failed | Outcome::TimedOut) => theme.accent_error,
                        _ => theme.gray_dim,
                    };
                    rail_width += g.width();
                    rail_spans.push(Span::styled(
                        g.to_string(),
                        Style::default().fg(color).add_modifier(base_mod),
                    ));
                }
            }
            if show_rail_count {
                let count_label =
                    executed_count_label(extra.and_then(|e| e.executed.as_deref()));
                let cnt = if rail_width > 0 {
                    format!(" {count_label}")
                } else {
                    count_label
                };
                rail_width += cnt.width();
                rail_spans.push(Span::styled(
                    cnt,
                    Style::default().fg(theme.gray).add_modifier(base_mod),
                ));
            }

            // Pad the rail+count column to the longest one shown, so the state text starts in one column.
            let widest = self.widest_rail_column(show_rail, show_rail_count);
            if widest > rail_width {
                rail_spans.push(Span::raw(" ".repeat(widest - rail_width)));
                rail_width = widest;
            }
        }

        let agents_str = if show_agents {
            extra
                .map(|e| e.agents.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| truncate_str(s, 26))
                .unwrap_or_default()
        } else {
            String::new()
        };

        let age_str = if show_age {
            fmt_age(now_ms.saturating_sub(run.updated_ms))
        } else {
            String::new()
        };

        let dur_str = if show_duration {
            let end_ms = if run.status.is_live() && !stalled {
                now_ms
            } else {
                run.finished_ms.unwrap_or(run.updated_ms)
            };
            let dur_ms = (end_ms - run.started_ms).max(0) as u64;
            fmt_duration(dur_ms)
        } else {
            String::new()
        };

        // When the modal supplies an inline preview for this selected row, avoid duplicating
        // the gate question or inline executed path on the row itself.
        let preview_replaces_row_detail = selected && self.inline_preview.is_some();
        let (raw_state_text, state_color) =
            if preview_replaces_row_detail && run.status == RunStatus::Waiting && !answered {
                let wait_target = run.waiting_on.as_deref().unwrap_or("checkpoint");
                (format!("waiting: {wait_target}"), theme.warning)
            } else {
                self.flow_state_text(run, extra, stalled, theme)
            };

        // Calculate fixed columns width:
        // "<glyph> " (2 cols) + optional gaps & columns
        let child_indent = if is_child { 2 } else { 0 };
        let base_prefix_w = glyph.width() + 1;
        let rail_col_w = if rail_width > 0 { 1 + rail_width } else { 0 };
        let agents_col_w = if !agents_str.is_empty() {
            1 + agents_str.width()
        } else {
            0
        };
        let age_col_w = if !age_str.is_empty() {
            1 + age_str.width()
        } else {
            0
        };
        let dur_col_w = if !dur_str.is_empty() {
            1 + dur_str.width()
        } else {
            0
        };

        let fixed_w = base_prefix_w + rail_col_w + agents_col_w + age_col_w + dur_col_w;
        let flex_budget = w.saturating_sub(fixed_w);

        let wrap_selected_waiting = !preview_replaces_row_detail
            && selected
            && run.status == RunStatus::Waiting
            && !answered
            && !raw_state_text.is_empty();
        let executed_path = format_executed_path(extra.and_then(|e| e.executed.as_deref()));
        let inline_path_available = !preview_replaces_row_detail
            && show_inline_path
            && !executed_path.is_empty()
            && flex_budget > 17;
        let (display_state_text, display_state_color) = if inline_path_available {
            if run.status == RunStatus::Completed || raw_state_text.is_empty() {
                (executed_path, theme.gray)
            } else if wrap_selected_waiting {
                (raw_state_text, state_color)
            } else {
                (format!("{raw_state_text} · {executed_path}"), state_color)
            }
        } else {
            (raw_state_text, state_color)
        };

        let (group_marker, group_badge) = match group_rep {
            Some((count, expanded)) => (
                if expanded { "▾ " } else { "▸ " },
                format!(" ({count})"),
            ),
            None => ("", String::new()),
        };

        // Title and state text share what is left. Every row uses the same title width, so the columns line up.
        let longest_title = self
            .runs
            .iter()
            .map(|r| r.title.width())
            .max()
            .unwrap_or(0)
            + if self.has_any_flow_group() { 6 } else { 0 };

        let (title_spans, state_str) =
            if flex_budget <= 17 || display_state_text.is_empty() && rail_width == 0 {
                let first = if wrap_selected_waiting {
                    let (first, _, _) = self.flow_question_lines(run, w, now_ms);
                    first
                } else {
                    String::new()
                };
                let avail = flex_budget.saturating_sub(child_indent);
                let combined = format!("{group_marker}{}{group_badge}", run.title);
                let cut = truncate_str(&combined, avail);
                let spans = if cut.is_empty() {
                    Vec::new()
                } else {
                    vec![Span::styled(
                        cut,
                        Style::default()
                            .fg(theme.text_primary)
                            .add_modifier(base_mod),
                    )]
                };
                (spans, first)
            } else {
                let half = (flex_budget - 1).div_euclid(2);
                let title_col = longest_title.clamp(16, half.max(16));
                let effective_title_col = title_col.saturating_sub(child_indent);
                let mut t_spans: Vec<Span<'static>> = Vec::new();
                let marker_w = group_marker.width();
                let badge_w = group_badge.width();
                let name_budget = effective_title_col.saturating_sub(marker_w + badge_w);
                let title = truncate_str(&run.title, name_budget);
                let used_w = marker_w + title.width() + badge_w;
                let pad = effective_title_col.saturating_sub(used_w);

                if !group_marker.is_empty() {
                    t_spans.push(Span::styled(
                        group_marker.to_string(),
                        Style::default().fg(theme.gray).add_modifier(base_mod),
                    ));
                }
                if !title.is_empty() {
                    t_spans.push(Span::styled(
                        title,
                        Style::default()
                            .fg(theme.text_primary)
                            .add_modifier(base_mod),
                    ));
                }
                if !group_badge.is_empty() {
                    t_spans.push(Span::styled(
                        group_badge,
                        Style::default().fg(theme.gray).add_modifier(base_mod),
                    ));
                }
                if pad > 0 {
                    t_spans.push(Span::raw(" ".repeat(pad)));
                }

                let state = if wrap_selected_waiting {
                    let (first, _, _) = self.flow_question_lines(run, w, now_ms);
                    first
                } else {
                    truncate_str(&display_state_text, flex_budget - 1 - title_col)
                };
                (t_spans, state)
            };

        let mut spans: Vec<Span<'static>> = Vec::new();
        if child_indent > 0 {
            spans.push(Span::raw(" ".repeat(child_indent)));
        }
        spans.push(Span::styled(
            format!("{glyph} "),
            Style::default().fg(glyph_color).add_modifier(base_mod),
        ));
        spans.extend(title_spans);
        if !rail_spans.is_empty() {
            spans.push(Span::raw(" "));
            spans.extend(rail_spans);
        }
        if !state_str.is_empty() {
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                state_str,
                Style::default()
                    .fg(display_state_color)
                    .add_modifier(base_mod),
            ));
        }

        // Right-aligned metadata columns (agents, age, duration) so rows align cleanly
        let mut right_spans: Vec<Span<'static>> = Vec::new();
        if !agents_str.is_empty() {
            right_spans.push(Span::raw(" "));
            right_spans.push(Span::styled(
                agents_str,
                Style::default().fg(theme.gray).add_modifier(base_mod),
            ));
        }
        if !age_str.is_empty() {
            right_spans.push(Span::raw(" "));
            right_spans.push(Span::styled(
                age_str,
                Style::default().fg(theme.gray).add_modifier(base_mod),
            ));
        }
        if !dur_str.is_empty() {
            right_spans.push(Span::raw(" "));
            right_spans.push(Span::styled(
                dur_str,
                Style::default().fg(theme.gray_dim).add_modifier(base_mod),
            ));
        }

        let left_w: usize = spans.iter().map(|s| s.content.width()).sum();
        let right_w: usize = right_spans.iter().map(|s| s.content.width()).sum();
        if right_w > 0 && left_w + right_w < w {
            spans.push(Span::raw(" ".repeat(w - left_w - right_w)));
        }
        spans.extend(right_spans);

        let line = Line::from(spans);
        buf.set_line(row.x, row.y, &line, row.width);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_section_flow_header(
        &self,
        buf: &mut Buffer,
        row: Rect,
        run: &RunSummary,
        glyph: &str,
        glyph_color: Color,
        stalled: bool,
        answered: bool,
        base_mod: Modifier,
        theme: &Theme,
        now_ms: i64,
    ) {
        let w = row.width as usize;
        let (state_word, state_color) = if stalled {
            ("stalled", theme.gray)
        } else if answered {
            ("answered", theme.gray)
        } else {
            match run.status {
                RunStatus::Waiting => ("waiting", theme.warning),
                RunStatus::Running => ("running", theme.accent_running),
                RunStatus::Completed => ("done", theme.gray),
                RunStatus::Failed => ("failed", theme.accent_error),
                RunStatus::TimedOut => ("timed out", theme.accent_error),
                RunStatus::Unknown => ("unknown", theme.gray_dim),
            }
        };

        let age_str = fmt_age(now_ms.saturating_sub(run.updated_ms));
        let glyph_prefix = format!("{glyph} ");
        let glyph_w = glyph_prefix.width();
        let right_w = state_word.width() + 1 + age_str.width();

        let mut spans: Vec<Span<'static>> = vec![Span::styled(
            glyph_prefix,
            Style::default().fg(glyph_color).add_modifier(base_mod),
        )];

        if w > glyph_w + 1 + right_w {
            let name_max = w - glyph_w - 1 - right_w;
            let name_cut = truncate_with_ellipsis(&run.flow_name, name_max);
            let gap = w - glyph_w - name_cut.width() - right_w;
            spans.push(Span::styled(
                name_cut,
                Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(base_mod),
            ));
            spans.push(Span::raw(" ".repeat(gap)));
            spans.push(Span::styled(
                state_word,
                Style::default().fg(state_color).add_modifier(base_mod),
            ));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                age_str,
                Style::default().fg(theme.gray).add_modifier(base_mod),
            ));
        } else {
            let name_cut = truncate_with_ellipsis(&run.flow_name, w.saturating_sub(glyph_w));
            spans.push(Span::styled(
                name_cut,
                Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(base_mod),
            ));
        }

        let line = Line::from(spans);
        buf.set_line(row.x, row.y, &line, row.width);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_waiting_group_row(
        &self,
        buf: &mut Buffer,
        row: Rect,
        key: &WaitingGroupKey,
        count: usize,
        expanded: bool,
        latest_updated_ms: i64,
        selected: bool,
        theme: &Theme,
        now_ms: i64,
    ) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }
        let base_mod = if selected {
            Modifier::BOLD
        } else {
            Modifier::empty()
        };
        if selected {
            buf.set_style(row, Style::default().bg(theme.bg_highlight));
        }

        let glyph = RunStatus::Waiting.glyph();
        let marker = if expanded { "▾ " } else { "▸ " };
        let count_str = format!("{count} waiting");
        let age_str = if w >= 64 {
            fmt_age(now_ms.saturating_sub(latest_updated_ms))
        } else {
            String::new()
        };

        let prefix_w = glyph.width() + 1;
        let age_col_w = if !age_str.is_empty() {
            1 + age_str.width()
        } else {
            0
        };
        let avail = w.saturating_sub(prefix_w + age_col_w);

        let mut spans: Vec<Span<'static>> = vec![Span::styled(
            format!("{glyph} "),
            Style::default().fg(theme.warning).add_modifier(base_mod),
        )];

        if avail > count_str.width() + marker.width() + 1 {
            let max_title = avail - 1 - count_str.width();
            let longest_title = self
                .runs
                .iter()
                .map(|r| r.title.width().max(r.flow_name.width()))
                .max()
                .unwrap_or(0)
                + 2;
            let title_col = longest_title.clamp(16.min(max_title), max_title);
            let name_budget = title_col.saturating_sub(marker.width());
            let label = truncate_str(&key.flow_name, name_budget);
            let used_w = marker.width() + label.width();
            let pad = title_col.saturating_sub(used_w);

            spans.push(Span::styled(
                marker.to_string(),
                Style::default().fg(theme.gray).add_modifier(base_mod),
            ));
            if !label.is_empty() {
                spans.push(Span::styled(
                    label,
                    Style::default()
                        .fg(theme.text_primary)
                        .add_modifier(base_mod),
                ));
            }
            if pad > 0 {
                spans.push(Span::raw(" ".repeat(pad)));
            }
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                count_str,
                Style::default().fg(theme.warning).add_modifier(base_mod),
            ));
        } else {
            let combined = format!("{marker}{} {count_str}", key.flow_name);
            let cut = truncate_str(&combined, avail);
            if !cut.is_empty() {
                spans.push(Span::styled(
                    cut,
                    Style::default()
                        .fg(theme.text_primary)
                        .add_modifier(base_mod),
                ));
            }
        }

        if !age_str.is_empty() {
            let left_w: usize = spans.iter().map(|s| s.content.width()).sum();
            let right_w = 1 + age_str.width();
            if left_w + right_w <= w {
                let gap = w - left_w - right_w;
                if gap > 0 {
                    spans.push(Span::raw(" ".repeat(gap)));
                }
                spans.push(Span::raw(" "));
                spans.push(Span::styled(
                    age_str,
                    Style::default().fg(theme.gray).add_modifier(base_mod),
                ));
            }
        }

        let line = Line::from(spans);
        buf.set_line(row.x, row.y, &line, row.width);
    }

    fn flow_question_lines(
        &self,
        run: &RunSummary,
        w: usize,
        now_ms: i64,
    ) -> (String, usize, Vec<String>) {
        let extra = self.extras.get(&run.run_id);
        let stalled = extra.map(|e| e.stalled).unwrap_or(false);
        let (raw_state_text, _) = self.flow_state_text(run, extra, stalled, &Theme::default());
        if raw_state_text.is_empty() || w == 0 {
            return (String::new(), 0, Vec::new());
        }

        let show_rail = w >= 48;
        let show_rail_count = w >= 80;
        let rail_width = self.widest_rail_column(show_rail, show_rail_count);
        let prefix_w = run.status.glyph().width() + 1;
        let rail_col_w = if rail_width > 0 { 1 + rail_width } else { 0 };
        let flex_budget = self.flow_row_base_flex_budget(run, w, now_ms);
        let longest_title = self
            .runs
            .iter()
            .map(|r| r.title.width())
            .max()
            .unwrap_or(0)
            + if self.has_any_flow_group() { 6 } else { 0 };

        if flex_budget <= 17 {
            let indent = prefix_w;
            let wrap_w = w.saturating_sub(indent).max(1);
            let mut lines = vec![String::new()];
            lines.extend(wrap_words(&raw_state_text, wrap_w));
            (String::new(), indent, lines)
        } else {
            let half = (flex_budget - 1).div_euclid(2);
            let title_col = longest_title.clamp(16, half.max(16));
            let indent = prefix_w + title_col + rail_col_w + 1;
            let state_w = (flex_budget - 1 - title_col).max(1);
            let lines = wrap_words(&raw_state_text, state_w);
            let first = lines.first().cloned().unwrap_or_default();
            (first, indent, lines)
        }
    }

    fn flow_state_text(
        &self,
        run: &RunSummary,
        extra: Option<&RowExtra>,
        stalled: bool,
        theme: &Theme,
    ) -> (String, Color) {
        if run.status == RunStatus::Waiting {
            if let Some(choice) = self.answered.get(&run.run_id) {
                let text = if choice.is_empty() {
                    "answered".to_string()
                } else {
                    format!("answered: {choice}")
                };
                return (text, theme.gray);
            }
            if let Some(q) = extra.and_then(|e| e.question.as_deref()).filter(|q| !q.is_empty()) {
                return (q.to_string(), theme.warning);
            }
            let wait_target = run.waiting_on.as_deref().unwrap_or("checkpoint");
            return (format!("waiting: {wait_target}"), theme.warning);
        }
        if stalled {
            let node = run.current_node.as_deref().unwrap_or("unknown");
            return (format!("stalled at {node}"), theme.gray);
        }
        match run.status {
            RunStatus::Running => {
                let node = run.current_node.as_deref().unwrap_or("running");
                let text = match run.status_detail.as_deref().filter(|d| !d.is_empty()) {
                    Some(detail) => format!("{node} · {detail}"),
                    None => node.to_string(),
                };
                (text, theme.accent_running)
            }
            RunStatus::Failed | RunStatus::TimedOut => {
                let err = run
                    .error
                    .as_deref()
                    .or(run.status_detail.as_deref())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| run.status.label());
                (err.to_string(), theme.accent_error)
            }
            RunStatus::Completed => ("done".to_string(), theme.gray),
            RunStatus::Waiting => unreachable!(),
            RunStatus::Unknown => (run.status.label().to_string(), theme.gray_dim),
        }
    }

    fn render_sessions(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        let indices = self.filtered_session_indices();
        if indices.is_empty() {
            let msg = if !self.session_filter.is_empty() || self.session_active_only {
                "No sessions match the filters"
            } else {
                "No sessions yet"
            };
            render_empty_centered(buf, area, msg, theme);
            return;
        }

        // Row 0 of `area` is the column header row in `theme.gray_dim`
        self.render_session_header(
            buf,
            Rect {
                x: area.x,
                y: area.y,
                width: area.width,
                height: 1,
            },
            theme,
        );

        let rows_h = area.height.saturating_sub(1) as usize;
        if rows_h == 0 {
            return;
        }

        let selected_pos = self
            .session_selected_id
            .as_ref()
            .and_then(|id| {
                indices
                    .iter()
                    .position(|&i| self.sessions.get(i).map(|s| &s.record_id) == Some(id))
            })
            .unwrap_or(0);

        if selected_pos < self.session_scroll {
            self.session_scroll = selected_pos;
        } else if selected_pos >= self.session_scroll + rows_h {
            self.session_scroll = (selected_pos + 1).saturating_sub(rows_h);
        }
        let max_scroll = indices.len().saturating_sub(rows_h);
        if self.session_scroll > max_scroll {
            self.session_scroll = max_scroll;
        }

        for (line_offset, &sess_idx) in indices
            .iter()
            .skip(self.session_scroll)
            .take(rows_h)
            .enumerate()
        {
            if let Some(sess) = self.sessions.get(sess_idx) {
                let y = area.y.saturating_add(1 + line_offset as u16);
                let row_rect = Rect {
                    x: area.x,
                    y,
                    width: area.width,
                    height: 1,
                };
                let is_selected =
                    self.session_selected_id.as_deref() == Some(sess.record_id.as_str());
                self.render_session_row(buf, row_rect, sess, is_selected, theme, now_ms);
            }
        }
    }

    fn render_session_header(&self, buf: &mut Buffer, row: Rect, theme: &Theme) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }
        let layout = SessionColumns::for_width(w);
        let style = Style::default().fg(theme.gray_dim);
        let line_str = layout.format_row(" ", "SESSION", "AGENT", "CWD", "MSGS", "TOKENS", "COST", "AGE");
        let line = Line::from(Span::styled(truncate_str(&line_str, w), style));
        buf.set_line(row.x, row.y, &line, row.width);
    }

    fn render_session_row(
        &self,
        buf: &mut Buffer,
        row: Rect,
        sess: &SessionSummary,
        selected: bool,
        theme: &Theme,
        now_ms: i64,
    ) {
        let w = row.width as usize;
        if w == 0 {
            return;
        }
        let base_mod = if selected {
            Modifier::BOLD
        } else {
            Modifier::empty()
        };
        if selected {
            buf.set_style(row, Style::default().bg(theme.bg_highlight));
        }

        let layout = SessionColumns::for_width(w);
        let (glyph, glyph_color) = if sess.closed {
            ("○", theme.gray_dim)
        } else {
            ("●", theme.accent_running)
        };
        let title_color = self
            .workflow_for_session(&sess.record_id)
            .map(|flow| Self::workflow_color(flow, theme))
            .unwrap_or(theme.text_primary);

        let cwd_last = last_path_component(&sess.cwd);
        let msgs = sess.messages.to_string();
        let tokens = fmt_tokens(sess.tokens);
        let cost = sess
            .cost_usd
            .map(|c| format!("${c:.2}"))
            .unwrap_or_default();
        let age = fmt_age(now_ms.saturating_sub(sess.last_used_ms));

        let spans = layout.build_spans(
            glyph,
            glyph_color,
            &sess.title,
            title_color,
            &sess.agent,
            cwd_last,
            &msgs,
            &tokens,
            &cost,
            &age,
            base_mod,
            theme,
        );
        let line = Line::from(spans);
        buf.set_line(row.x, row.y, &line, row.width);
    }

    fn workflow_for_session(&self, record_id: &str) -> Option<&str> {
        self.runs
            .iter()
            .filter(|r| {
                self.extras
                    .get(&r.run_id)
                    .is_some_and(|extra| extra.record_ids.iter().any(|id| id == record_id))
            })
            .max_by_key(|r| r.started_ms)
            .map(|r| r.flow_name.as_str())
    }

    fn workflow_color(name: &str, theme: &Theme) -> Color {
        let palette = [
            theme.path,
            theme.running,
            theme.accent_model,
            theme.accent_plan,
            theme.accent_skill,
            theme.accent_remember,
        ];
        let mut hash: u64 = 0;
        for &b in name.as_bytes() {
            hash = hash.wrapping_mul(31).wrapping_add(b as u64);
        }
        palette[(hash as usize) % palette.len()]
    }
}

struct SessionColumns {
    width: usize,
    show_agent: bool,
    show_cwd: bool,
    show_msgs: bool,
    show_tokens: bool,
    show_cost: bool,
    show_age: bool,
}

impl SessionColumns {
    const AGENT_W: usize = 12;
    const CWD_W: usize = 14;
    const MSGS_W: usize = 5;
    const TOKENS_W: usize = 7;
    const COST_W: usize = 7;
    const AGE_W: usize = 5;

    fn for_width(width: usize) -> Self {
        // Drop columns from the right as width shrinks:
        // Order from left to right: glyph(2) + title + agent + cwd + msgs + tokens + cost + age
        // Drop from right: age (<56), cost (<110), tokens (<96), msgs (<84), cwd (<70), agent (<54)
        let show_agent = width >= 46;
        let show_cwd = width >= 64;
        let show_msgs = width >= 74;
        let show_tokens = width >= 86;
        let show_cost = width >= 98;
        let show_age = width >= 108;
        Self {
            width,
            show_agent,
            show_cwd,
            show_msgs,
            show_tokens,
            show_cost,
            show_age,
        }
    }

    fn title_width(&self) -> usize {
        let mut fixed = 2; // glyph + space
        if self.show_agent {
            fixed += 1 + Self::AGENT_W;
        }
        if self.show_cwd {
            fixed += 1 + Self::CWD_W;
        }
        if self.show_msgs {
            fixed += 1 + Self::MSGS_W;
        }
        if self.show_tokens {
            fixed += 1 + Self::TOKENS_W;
        }
        if self.show_cost {
            fixed += 1 + Self::COST_W;
        }
        if self.show_age {
            fixed += 1 + Self::AGE_W;
        }
        self.width.saturating_sub(fixed).max(1)
    }

    #[allow(clippy::too_many_arguments)]
    fn format_row(
        &self,
        glyph: &str,
        title: &str,
        agent: &str,
        cwd: &str,
        msgs: &str,
        tokens: &str,
        cost: &str,
        age: &str,
    ) -> String {
        let tw = self.title_width();
        let mut out = format!("{} {}", glyph, pad_right(&truncate_str(title, tw), tw));
        if self.show_agent {
            out.push(' ');
            out.push_str(&pad_right(&truncate_str(agent, Self::AGENT_W), Self::AGENT_W));
        }
        if self.show_cwd {
            out.push(' ');
            out.push_str(&pad_right(&truncate_str(cwd, Self::CWD_W), Self::CWD_W));
        }
        if self.show_msgs {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(msgs, Self::MSGS_W), Self::MSGS_W));
        }
        if self.show_tokens {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(tokens, Self::TOKENS_W), Self::TOKENS_W));
        }
        if self.show_cost {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(cost, Self::COST_W), Self::COST_W));
        }
        if self.show_age {
            out.push(' ');
            out.push_str(&pad_left(&truncate_str(age, Self::AGE_W), Self::AGE_W));
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn build_spans(
        &self,
        glyph: &str,
        glyph_color: Color,
        title: &str,
        title_color: Color,
        agent: &str,
        cwd: &str,
        msgs: &str,
        tokens: &str,
        cost: &str,
        age: &str,
        base_mod: Modifier,
        theme: &Theme,
    ) -> Vec<Span<'static>> {
        let tw = self.title_width();
        let mut spans = Vec::new();
        spans.push(Span::styled(
            format!("{glyph} "),
            Style::default().fg(glyph_color).add_modifier(base_mod),
        ));
        spans.push(Span::styled(
            pad_right(&truncate_str(title, tw), tw),
            Style::default().fg(title_color).add_modifier(base_mod),
        ));
        let sec_style = Style::default().fg(theme.gray).add_modifier(base_mod);
        if self.show_agent {
            spans.push(Span::styled(
                format!(" {}", pad_right(&truncate_str(agent, Self::AGENT_W), Self::AGENT_W)),
                sec_style,
            ));
        }
        if self.show_cwd {
            spans.push(Span::styled(
                format!(" {}", pad_right(&truncate_str(cwd, Self::CWD_W), Self::CWD_W)),
                sec_style,
            ));
        }
        if self.show_msgs {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(msgs, Self::MSGS_W), Self::MSGS_W)),
                sec_style,
            ));
        }
        if self.show_tokens {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(tokens, Self::TOKENS_W), Self::TOKENS_W)),
                sec_style,
            ));
        }
        if self.show_cost {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(cost, Self::COST_W), Self::COST_W)),
                sec_style,
            ));
        }
        if self.show_age {
            spans.push(Span::styled(
                format!(" {}", pad_left(&truncate_str(age, Self::AGE_W), Self::AGE_W)),
                sec_style,
            ));
        }
        spans
    }
}

fn wrap_words(text: &str, max_w: usize) -> Vec<String> {
    let max_w = max_w.max(1);
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0;
    for word in text.split_whitespace() {
        let ww = word.width();
        if cur.is_empty() {
            if ww <= max_w {
                cur.push_str(word);
                cur_w = ww;
            } else {
                for ch in word.chars() {
                    let cw = ch.to_string().width();
                    if cur_w + cw > max_w && !cur.is_empty() {
                        lines.push(std::mem::take(&mut cur));
                        cur_w = 0;
                    }
                    cur.push(ch);
                    cur_w += cw;
                }
            }
        } else if cur_w + 1 + ww <= max_w {
            cur.push(' ');
            cur.push_str(word);
            cur_w += 1 + ww;
        } else {
            lines.push(std::mem::take(&mut cur));
            cur.clear();
            cur_w = 0;
            if ww <= max_w {
                cur.push_str(word);
                cur_w = ww;
            } else {
                for ch in word.chars() {
                    let cw = ch.to_string().width();
                    if cur_w + cw > max_w && !cur.is_empty() {
                        lines.push(std::mem::take(&mut cur));
                        cur_w = 0;
                    }
                    cur.push(ch);
                    cur_w += cw;
                }
            }
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn pad_right(s: &str, width: usize) -> String {
    let w = s.width();
    if w >= width {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(width - w))
    }
}

fn fmt_started(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|utc| {
            utc.with_timezone(&chrono::Local)
                .format("%b %d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

fn truncate_with_ellipsis(s: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if s.width() <= max_width {
        return s.to_string();
    }
    if max_width == 1 {
        return "…".to_string();
    }
    let limit = max_width - 1;
    let mut out = String::new();
    let mut used = 0;
    let mut buf = [0u8; 4];
    for ch in s.chars() {
        let cw = ch.encode_utf8(&mut buf).width();
        if used + cw > limit {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out.push('…');
    out
}

fn pad_left(s: &str, width: usize) -> String {
    let w = s.width();
    if w >= width {
        s.to_string()
    } else {
        format!("{}{s}", " ".repeat(width - w))
    }
}

fn last_path_component(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return path;
    }
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(trimmed)
}

fn fmt_tokens(tokens: u64) -> String {
    if tokens == 0 {
        return "0".to_string();
    }
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}k", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

fn join_span_groups(groups: &[&Vec<Span<'static>>], theme: &Theme) -> Vec<Span<'static>> {
    let mut out: Vec<Span<'static>> = Vec::new();
    for g in groups {
        if g.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(Span::styled("  ", Style::default().fg(theme.gray_dim)));
        }
        out.extend((*g).iter().cloned());
    }
    out
}

fn render_empty_centered(buf: &mut Buffer, area: Rect, msg: &str, theme: &Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let y = area.y.saturating_add(area.height / 2);
    let cut = truncate_str(msg, area.width as usize);
    let mw = cut.width() as u16;
    let x = area.x.saturating_add(area.width.saturating_sub(mw) / 2);
    let line = Line::from(Span::styled(cut, Style::default().fg(theme.gray_dim)));
    buf.set_line(x, y, &line, area.width.saturating_sub(x - area.x));
}

fn executed_count_label(executed: Option<&[(String, Outcome)]>) -> String {
    match executed {
        None => "steps unknown".to_string(),
        Some([]) => "no steps ran".to_string(),
        Some([_]) => "1 step ran".to_string(),
        Some(steps) => format!("{} steps ran", steps.len()),
    }
}

fn format_executed_path(executed: Option<&[(String, Outcome)]>) -> String {
    let Some(steps) = executed else {
        return String::new();
    };
    if steps.is_empty() {
        return String::new();
    }
    steps
        .iter()
        .map(|(node_id, outcome)| format!("{} {node_id}", NodeState::Done(*outcome).glyph()))
        .collect::<Vec<_>>()
        .join(" → ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn make_run(id: &str, title: &str, status: RunStatus, updated_ms: i64) -> RunSummary {
        RunSummary {
            run_id: id.to_string(),
            dir: PathBuf::from(format!("/tmp/runs/{id}")),
            flow_name: format!("flow-{id}"),
            title: title.to_string(),
            status,
            started_ms: updated_ms - 5_000,
            updated_ms,
            finished_ms: matches!(
                status,
                RunStatus::Completed | RunStatus::Failed | RunStatus::TimedOut
            )
            .then_some(updated_ms),
            current_node: Some("build_node".to_string()),
            waiting_on: (status == RunStatus::Waiting).then(|| "approve_step".to_string()),
            status_detail: None,
            error: (status == RunStatus::Failed).then(|| "exit code 1".to_string()),
        }
    }

    fn make_session(id: &str, title: &str, closed: bool, last_used_ms: i64) -> SessionSummary {
        SessionSummary {
            record_id: id.to_string(),
            acp_session_id: format!("acp-{id}"),
            name: format!("name-{id}"),
            title: title.to_string(),
            agent: "grok".to_string(),
            model: String::new(),
            cwd: "/workspace/my-repo".to_string(),
            created_ms: last_used_ms - 10_000,
            last_used_ms,
            closed,
            messages: 12,
            tokens: 12_300,
            cost_usd: Some(0.12),
            stream_path: PathBuf::from(format!("/tmp/sessions/{id}.stream.ndjson")),
        }
    }

    fn row_text(buf: &Buffer, y: u16) -> String {
        let w = buf.area.width;
        let mut s = String::new();
        for x in 0..w {
            s.push_str(buf[(x, y)].symbol());
        }
        s.trim_end().to_string()
    }

    fn all_text(buf: &Buffer) -> String {
        (0..buf.area.height)
            .map(|y| row_text(buf, y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn stalled_running_run_is_placed_under_finished_with_stalled_at() {
        let mut state = LedgerState::new();
        state.flow_order = FlowOrder::Grouped;
        state.flow_columns = true;
        let mut stalled_run = make_run("r-stalled", "Stalled Run", RunStatus::Running, 5000);
        stalled_run.current_node = Some("deploy_step".to_string());
        let done_run = make_run("r-done", "Older Done", RunStatus::Completed, 2000);
        state.set_runs(vec![done_run, stalled_run]);

        let mut extras = HashMap::new();
        extras.insert(
            "r-stalled".to_string(),
            RowExtra {
                rail: vec![],
                executed: None,
                agents: String::new(),
                stalled: true,
                question: None,
                answers: None,
                flow_path: None,
                record_ids: Vec::new(),
            },
        );
        state.set_extras(extras);

        // Stalled run is not considered live, but remains under Running with its stalled label.
        assert!(!state.any_live());

        let theme = Theme::default();
        let mut buf = Buffer::empty(Rect::new(0, 0, 100, 10));
        let area_ = buf.area;
        state.render(&mut buf, area_, &theme, 10_000);
        let text = all_text(&buf);
        assert!(!text.contains("Waiting for input"), "{text}");
        assert!(text.contains("Running 1"), "{text}");
        assert!(text.contains("Recent outcomes 1"), "{text}");
        assert!(text.contains("⊘ Stalled Run"));
        assert!(text.contains("stalled at deploy_step"));
    }

    #[test]
    fn set_runs_preserves_selected_run_id_and_any_live() {
        let mut state = LedgerState::new();
        state.set_runs(vec![
            make_run("r1", "Run 1", RunStatus::Completed, 2000),
            make_run("r2", "Run 2", RunStatus::Completed, 1000),
        ]);
        assert!(!state.any_live());

        state.handle_key(&key(KeyCode::Down));
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("r2"));

        // Refresh runs with a new live run at the top; r2 stays selected
        state.set_runs(vec![
            make_run("r3", "Run 3", RunStatus::Running, 3000),
            make_run("r1", "Run 1", RunStatus::Completed, 2000),
            make_run("r2", "Run 2", RunStatus::Completed, 1000),
        ]);
        assert!(state.any_live());
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("r2"));
    }

    #[test]
    fn answered_gate_row_count_includes_the_answered_gate_and_matches_the_rail() {
        let rail = vec![
            NodeState::Done(Outcome::Ok),
            NodeState::Done(Outcome::Ok),
            NodeState::Done(Outcome::Ok),
            NodeState::Waiting,
            NodeState::NotRun,
            NodeState::NotRun,
        ];
        let render = |answered: bool| {
            let mut state = LedgerState::new();
            state.flow_order = FlowOrder::Grouped;
        state.flow_columns = true;
            state.set_runs(vec![
                make_run("r-wait", "Ship flow", RunStatus::Waiting, 9_000),
                make_run("r-next", "Fix flow", RunStatus::Completed, 8_000),
            ]);
            let mut extras = HashMap::new();
            extras.insert(
                "r-wait".to_string(),
                RowExtra {
                    rail: rail.clone(),
                    executed: Some(vec![
                        ("a".to_string(), Outcome::Ok),
                        ("b".to_string(), Outcome::Ok),
                        ("c".to_string(), Outcome::Ok),
                    ]),
                    agents: String::new(),
                    stalled: false,
                    question: Some("Ship it?".to_string()),
                    answers: None,
                    flow_path: None,
                    record_ids: Vec::new(),
                },
            );
            if answered {
                extras.insert(
                    "r-next".to_string(),
                    RowExtra {
                        rail: vec![],
                        executed: None,
                        agents: String::new(),
                        stalled: false,
                        question: None,
                        answers: Some(GateAnswer {
                            run_id: "r-wait".to_string(),
                            choice: "Accept".to_string(),
                        }),
                        flow_path: None,
                        record_ids: Vec::new(),
                    },
                );
            }
            state.set_extras(extras);
            let mut buf = Buffer::empty(Rect::new(0, 0, 120, 14));
            let area_ = buf.area;
            state.render(&mut buf, area_, &Theme::default(), 10_000);
            all_text(&buf)
        };

        let answered = render(true);
        assert!(
            answered.contains("✓✓✓✓○○ 3 steps ran"),
            "answered row: {answered}"
        );
        assert!(!answered.contains("4/6"));

        let waiting = render(false);
        assert!(
            waiting.contains("✓✓✓◐○○ 3 steps ran"),
            "waiting row: {waiting}"
        );
    }

    #[test]
    fn answered_gate_counts_only_unanswered_and_moves_answered_to_finished() {
        let mut state = LedgerState::new();
        state.flow_order = FlowOrder::Grouped;
        state.flow_columns = true;
        state.set_runs(vec![
            make_run("r-old-wait", "Old Gate", RunStatus::Waiting, 1_000),
            make_run("r-new-wait", "New Gate", RunStatus::Waiting, 2_000),
            make_run("r-next", "Next Flow", RunStatus::Completed, 3_000),
        ]);
        let mut extras = HashMap::new();
        extras.insert(
            "r-old-wait".to_string(),
            RowExtra {
                rail: vec![NodeState::Waiting],
                executed: None,
                agents: String::new(),
                stalled: false,
                question: Some("Continue old?".to_string()),
                answers: None,
                flow_path: None,
                record_ids: Vec::new(),
            },
        );
        extras.insert(
            "r-new-wait".to_string(),
            RowExtra {
                rail: vec![NodeState::Waiting],
                executed: None,
                agents: String::new(),
                stalled: false,
                question: Some("Continue new?".to_string()),
                answers: None,
                flow_path: None,
                record_ids: Vec::new(),
            },
        );
        extras.insert(
            "r-next".to_string(),
            RowExtra {
                rail: vec![NodeState::Done(Outcome::Ok)],
                executed: None,
                agents: String::new(),
                stalled: false,
                question: None,
                answers: Some(GateAnswer {
                    run_id: "r-old-wait".to_string(),
                    choice: "Approve".to_string(),
                }),
                flow_path: None,
                record_ids: Vec::new(),
            },
        );
        state.set_extras(extras);

        let theme = Theme::default();
        let mut buf = Buffer::empty(Rect::new(0, 0, 100, 14));
        let area = buf.area;
        state.render(&mut buf, area, &theme, 10_000);
        let full = all_text(&buf);
        assert!(full.contains("1 needs you"));
        assert!(full.contains("Waiting for input 1"));
        assert!(full.contains("Recent outcomes 2"));
        let fin_pos = full.find("Recent outcomes 2").unwrap_or(0);
        let old_pos = full.find("Old Gate").unwrap_or(0);
        assert!(old_pos > fin_pos);
    }

    fn make_named_run(
        id: &str,
        flow_name: &str,
        title: &str,
        status: RunStatus,
        started_ms: i64,
        updated_ms: i64,
    ) -> RunSummary {
        let mut r = make_run(id, title, status, updated_ms);
        r.flow_name = flow_name.to_string();
        r.started_ms = started_ms;
        r
    }

    #[test]
    fn finished_group_tie_breaks_representative_and_order_by_run_id() {
        let mut state = LedgerState::new();
        state.flow_order = FlowOrder::Grouped;
        state.flow_columns = true;
        state.set_runs(vec![
            make_named_run("2026-01-01-a", "ci", "CI A", RunStatus::Completed, 5_000, 5_500),
            make_named_run("2026-01-01-c", "ci", "CI C", RunStatus::Completed, 5_000, 5_100),
            make_named_run("2026-01-01-b", "ci", "CI B", RunStatus::Failed, 5_000, 5_900),
        ]);

        // Greatest run_id wins the started_ms tie.
        assert_eq!(
            state.selected_run().map(|r| r.run_id.as_str()),
            Some("2026-01-01-c")
        );

        // Expanding lists remaining members descending by run_id.
        assert_eq!(
            state.handle_key(&key(KeyCode::Char(' '))),
            LedgerOutcome::Changed
        );
        state.handle_key(&key(KeyCode::Down));
        assert_eq!(
            state.selected_run().map(|r| r.run_id.as_str()),
            Some("2026-01-01-b")
        );
        state.handle_key(&key(KeyCode::Down));
        assert_eq!(
            state.selected_run().map(|r| r.run_id.as_str()),
            Some("2026-01-01-a")
        );
    }

    #[test]
    fn finished_group_search_matches_older_id_and_refresh_preserves_selection() {
        let mut state = LedgerState::new();
        state.flow_order = FlowOrder::Grouped;
        state.flow_columns = true;
        let r1 = make_named_run("run-001", "deploy", "Deploy", RunStatus::Completed, 1_000, 1_500);
        let r2 = make_named_run("run-002", "deploy", "Deploy", RunStatus::Completed, 2_000, 2_500);
        let r3 = make_named_run("run-003", "deploy", "Deploy", RunStatus::Completed, 3_000, 3_500);
        state.set_runs(vec![r1.clone(), r2.clone(), r3.clone()]);

        // Folded initially; representative is run-003.
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("run-003"));

        // Search matches older folded ID run-001 -> selectable immediately.
        state.handle_key(&key(KeyCode::Char('/')));
        for ch in "run-001".chars() {
            state.handle_key(&key(KeyCode::Char(ch)));
        }
        state.handle_key(&key(KeyCode::Enter));
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("run-001"));

        // Clear filter: run-001 stays selected (group expands so it stays visible).
        state.handle_key(&key(KeyCode::Esc));
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("run-001"));

        // Collapse explicitly -> moves to rep run-003.
        state.handle_key(&key(KeyCode::Char(' ')));
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("run-003"));

        // Refresh adds a newer finished run-004 of the same flow: selection stays on run-003.
        let r4 = make_named_run("run-004", "deploy", "Deploy", RunStatus::Completed, 4_000, 4_500);
        state.set_runs(vec![r1, r2, r3, r4]);
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("run-003"));
    }

    #[test]
    fn stalled_running_and_answered_waiting_same_flow_name_stay_individual() {
        let mut state = LedgerState::new();
        state.flow_order = FlowOrder::Grouped;
        state.flow_columns = true;
        let r1 = make_named_run("r1", "deploy", "Deploy 1", RunStatus::Completed, 1_000, 1_500);
        let r2 = make_named_run("r2", "deploy", "Deploy 2", RunStatus::Completed, 2_000, 2_500);
        let stalled =
            make_named_run("r-stalled", "deploy", "Deploy Stalled", RunStatus::Running, 3_000, 3_500);
        let answered =
            make_named_run("r-ans", "deploy", "Deploy Gate", RunStatus::Waiting, 4_000, 4_500);
        let next =
            make_named_run("r-next", "other", "Followup", RunStatus::Completed, 5_000, 5_500);
        let mut extras = HashMap::new();
        extras.insert(
            "r-stalled".to_string(),
            RowExtra {
                rail: vec![],
                executed: None,
                agents: String::new(),
                stalled: true,
                question: None,
                answers: None,
                flow_path: None,
                record_ids: Vec::new(),
            },
        );
        extras.insert(
            "r-next".to_string(),
            RowExtra {
                rail: vec![],
                executed: None,
                agents: String::new(),
                stalled: false,
                question: None,
                answers: Some(GateAnswer {
                    run_id: "r-ans".to_string(),
                    choice: "Ship".to_string(),
                }),
                flow_path: None,
                record_ids: Vec::new(),
            },
        );
        // Extras first so the initial selection sees r-ans as already answered.
        state.set_extras(extras);
        state.set_runs(vec![r1, r2, stalled, answered, next]);

        // r-stalled stays under Running; r-next, r-ans, and the r2/r1 group are under Recent outcomes.
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 14));
        let area = buf.area;
        state.render(&mut buf, area, &Theme::default(), 10_000);
        let text = all_text(&buf);
        assert!(!text.contains("Waiting for input"), "{text}");
        assert!(text.contains("Running 1"), "{text}");
        assert!(text.contains("Recent outcomes 4"), "{text}");
        assert!(text.contains("(2)"), "{text}");

        // Walk down: r-stalled (Running) -> r-next -> r-ans -> r2 (group).
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("r-stalled"));
        assert_eq!(state.handle_key(&key(KeyCode::Char(' '))), LedgerOutcome::Unchanged);

        state.handle_key(&key(KeyCode::Down));
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("r-next"));
        assert_eq!(state.handle_key(&key(KeyCode::Char(' '))), LedgerOutcome::Unchanged);

        state.handle_key(&key(KeyCode::Down));
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("r-ans"));
        assert_eq!(state.handle_key(&key(KeyCode::Char(' '))), LedgerOutcome::Unchanged);

        state.handle_key(&key(KeyCode::Down));
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("r2"));
        assert!(state.selected_run_is_finished_group());
        assert_eq!(state.handle_key(&key(KeyCode::Char(' '))), LedgerOutcome::Changed);
        state.handle_key(&key(KeyCode::Down));
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("r1"));
        assert!(!state.selected_run_is_finished_group());
    }

    #[test]
    fn session_row_workflow_conflict_latest_started_wins() {
        let mut r_old = make_run("r-old", "Deploy Run", RunStatus::Completed, 6_000);
        r_old.started_ms = 1_000;
        r_old.flow_name = "deploy".to_string();

        let mut r_new = make_run("r-new", "Ship Run", RunStatus::Completed, 7_000);
        r_new.started_ms = 2_000;
        r_new.flow_name = "ship".to_string();

        let extras = HashMap::from([
            (
                "r-old".to_string(),
                RowExtra {
                    record_ids: vec!["rec-shared".to_string()],
                    ..RowExtra::default()
                },
            ),
            (
                "r-new".to_string(),
                RowExtra {
                    record_ids: vec!["rec-shared".to_string()],
                    ..RowExtra::default()
                },
            ),
        ]);

        let mut state = LedgerState::new();
        state.set_runs(vec![r_old, r_new]);
        state.set_extras(extras);
        state.set_sessions(vec![make_session("rec-shared", "Shared Turn", false, 7_000)]);
        state.handle_key(&key(KeyCode::Tab));

        let theme = Theme::default();
        let area = Rect::new(0, 0, 120, 10);
        let mut buf = Buffer::empty(area);
        state.render_sessions(&mut buf, area, &theme, 8_000);

        let mut fg = None;
        for y in 0..buf.area.height {
            let text = row_text(&buf, y);
            if let Some(byte_idx) = text.find("Shared Turn") {
                let x = text[..byte_idx].chars().count() as u16;
                fg = Some(buf[(x, y)].fg);
                break;
            }
        }
        assert_eq!(fg, Some(theme.accent_skill));
    }

    #[test]
    fn unanswered_waiting_run_remains_in_needs_you_and_reverts_when_answer_removed() {
        let mut state = LedgerState::new();
        state.flow_order = FlowOrder::Grouped;
        state.flow_columns = true;
        state.set_runs(vec![
            make_run("r-wait", "Gate Run", RunStatus::Waiting, 1_000),
            make_run("r-ans", "Answering Run", RunStatus::Failed, 2_000),
        ]);
        let mut extras_unanswered = HashMap::new();
        extras_unanswered.insert(
            "r-wait".to_string(),
            RowExtra {
                rail: vec![NodeState::Waiting],
                executed: None,
                agents: String::new(),
                stalled: false,
                question: Some("Proceed?".to_string()),
                answers: None,
                flow_path: None,
                record_ids: Vec::new(),
            },
        );
        state.set_extras(extras_unanswered.clone());

        let theme = Theme::default();
        let mut buf = Buffer::empty(Rect::new(0, 0, 100, 12));
        let area = buf.area;
        state.render(&mut buf, area, &theme, 10_000);
        let full = all_text(&buf);
        assert!(full.contains("1 needs you"));
        assert!(full.contains("Waiting for input 1"));

        let mut extras_answered = extras_unanswered.clone();
        extras_answered.insert(
            "r-ans".to_string(),
            RowExtra {
                rail: vec![],
                executed: None,
                agents: String::new(),
                stalled: false,
                question: None,
                answers: Some(GateAnswer {
                    run_id: "r-wait".to_string(),
                    choice: "Yes".to_string(),
                }),
                flow_path: None,
                record_ids: Vec::new(),
            },
        );
        state.set_extras(extras_answered);
        let mut buf2 = Buffer::empty(Rect::new(0, 0, 100, 12));
        state.render(&mut buf2, area, &theme, 10_000);
        assert!(!all_text(&buf2).contains("needs you"));

        // Replace extras without the answering run: counts as needing you again
        state.set_extras(extras_unanswered);
        let mut buf3 = Buffer::empty(Rect::new(0, 0, 100, 12));
        state.render(&mut buf3, area, &theme, 10_000);
        let full3 = all_text(&buf3);
        assert!(full3.contains("1 needs you"));
        assert!(full3.contains("Waiting for input 1"));
    }

    #[test]
    fn set_extras_before_set_runs_matches_reverse_and_latest_started_wins() {
        let runs = vec![
            make_run("r-wait", "Waiting Gate", RunStatus::Waiting, 1_000),
            make_run("r-ans-1", "Answer 1", RunStatus::Completed, 2_000),
            make_run("r-ans-2", "Answer 2", RunStatus::Completed, 5_000),
        ];
        let mut extras = HashMap::new();
        extras.insert(
            "r-wait".to_string(),
            RowExtra {
                rail: vec![NodeState::Waiting],
                executed: None,
                agents: String::new(),
                stalled: false,
                question: Some("Which?".to_string()),
                answers: None,
                flow_path: None,
                record_ids: Vec::new(),
            },
        );
        extras.insert(
            "r-ans-1".to_string(),
            RowExtra {
                rail: vec![],
                executed: None,
                agents: String::new(),
                stalled: false,
                question: None,
                answers: Some(GateAnswer {
                    run_id: "r-wait".to_string(),
                    choice: "OldChoice".to_string(),
                }),
                flow_path: None,
                record_ids: Vec::new(),
            },
        );
        extras.insert(
            "r-ans-2".to_string(),
            RowExtra {
                rail: vec![],
                executed: None,
                agents: String::new(),
                stalled: false,
                question: None,
                answers: Some(GateAnswer {
                    run_id: "r-wait".to_string(),
                    choice: "NewChoice".to_string(),
                }),
                flow_path: None,
                record_ids: Vec::new(),
            },
        );

        let mut s1 = LedgerState::new();
        s1.flow_order = FlowOrder::Grouped;
        s1.flow_columns = true;
        s1.set_extras(extras.clone());
        s1.set_runs(runs.clone());

        let mut s2 = LedgerState::new();
        s2.flow_order = FlowOrder::Grouped;
        s2.flow_columns = true;
        s2.set_runs(runs);
        s2.set_extras(extras);

        assert_eq!(s1.answered_choice("r-wait"), Some("NewChoice"));
        assert_eq!(s2.answered_choice("r-wait"), Some("NewChoice"));
        assert_eq!(s1.answered_choice("r-ans-1"), None);
        assert_eq!(s1.answered_choice("nonexistent"), None);

        let theme = Theme::default();
        let mut b1 = Buffer::empty(Rect::new(0, 0, 100, 12));
        let mut b2 = Buffer::empty(Rect::new(0, 0, 100, 12));
        let area = b1.area;
        s1.render(&mut b1, area, &theme, 10_000);
        s2.render(&mut b2, area, &theme, 10_000);
        let t1 = all_text(&b1);
        assert_eq!(t1, all_text(&b2));
        assert!(t1.contains("answered: NewChoice"));
        assert!(!t1.contains("Which?"));
    }

    #[test]
    fn waiting_groups_separate_by_source_root_and_recorded_flow_path() {
        let mut r_proj_a1 = make_named_run("a1", "ship", "Ship A1", RunStatus::Waiting, 1_000, 5_000);
        let mut r_proj_a2 = make_named_run("a2", "ship", "Ship A2", RunStatus::Waiting, 2_000, 6_000);
        let mut r_proj_b = make_named_run("b1", "ship", "Ship B1", RunStatus::Waiting, 3_000, 4_000);
        let mut r_missing_a1 = make_named_run("m1", "ship", "Ship M1", RunStatus::Waiting, 1_000, 3_000);
        let mut r_missing_a2 = make_named_run("m2", "ship", "Ship M2", RunStatus::Waiting, 1_500, 2_500);
        let mut r_missing_other_root =
            make_named_run("m3", "ship", "Ship M3", RunStatus::Waiting, 1_000, 1_000);

        r_proj_a1.dir = PathBuf::from("/tmp/root-a/a1");
        r_proj_a2.dir = PathBuf::from("/tmp/root-a/a2");
        r_proj_b.dir = PathBuf::from("/tmp/root-a/b1");
        r_missing_a1.dir = PathBuf::from("/tmp/root-a/m1");
        r_missing_a2.dir = PathBuf::from("/tmp/root-a/m2");
        r_missing_other_root.dir = PathBuf::from("/tmp/root-b/m3");

        let mut extras = HashMap::new();
        for (id, path) in [
            ("a1", Some("/proj-a/ship.yaml")),
            ("a2", Some("/proj-a/ship.yaml")),
            ("b1", Some("/proj-b/ship.yaml")),
            ("m1", None),
            ("m2", None),
            ("m3", None),
        ] {
            extras.insert(
                id.to_string(),
                RowExtra {
                    flow_path: path.map(PathBuf::from),
                    ..RowExtra::default()
                },
            );
        }

        let mut state = LedgerState::new();
        state.flow_order = FlowOrder::Grouped;
        state.flow_columns = true;
        state.set_extras(extras);
        state.set_runs(vec![
            r_proj_a1,
            r_proj_a2,
            r_proj_b,
            r_missing_a1,
            r_missing_a2,
            r_missing_other_root,
        ]);

        // Order by newest updated_ms:
        // 1. WaitingGroup (proj-a, 2 members, updated 6000)
        // 2. Single run b1 (proj-b, updated 4000)
        // 3. WaitingGroup (missing path in root-a, 2 members, updated 3000)
        // 4. Single run m3 (missing path in root-b, updated 1000)
        assert_eq!(state.selected_waiting_group(), Some(("ship", 2)));
        assert!(state.selected_run().is_none());

        state.handle_key(&key(KeyCode::Down));
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("b1"));
        assert!(state.selected_waiting_group().is_none());

        state.handle_key(&key(KeyCode::Down));
        assert_eq!(state.selected_waiting_group(), Some(("ship", 2)));
        assert!(state.selected_run().is_none());

        state.handle_key(&key(KeyCode::Down));
        assert_eq!(state.selected_run().map(|r| r.run_id.as_str()), Some("m3"));
        assert!(state.selected_waiting_group().is_none());
    }

    #[test]
    fn five_unanswered_and_two_answered_native_waits_group_as_five_with_two_under_recent_outcomes() {
        let mut runs = Vec::new();
        let mut extras = HashMap::new();
        for i in 1..=5 {
            let id = format!("w-{i}");
            runs.push(make_named_run(
                &id,
                "ship: slugify",
                &format!("Ship {i}"),
                RunStatus::Waiting,
                i * 1_000,
                i * 1_000,
            ));
            extras.insert(
                id,
                RowExtra {
                    rail: vec![NodeState::Waiting],
                    question: Some(format!("Ship {i}?")),
                    ..RowExtra::default()
                },
            );
        }
        for (i, choice) in [(6, "Accept"), (7, "Retry")] {
            let wait_id = format!("w-{i}");
            let cont_id = format!("cont-{i}");
            runs.push(make_named_run(
                &wait_id,
                "ship: slugify",
                &format!("Answered {i}"),
                RunStatus::Waiting,
                i * 1_000,
                i * 1_000,
            ));
            runs.push(make_named_run(
                &cont_id,
                "ship-next",
                &format!("Continuation {i}"),
                RunStatus::Completed,
                i * 1_000 + 500,
                i * 1_000 + 500,
            ));
            extras.insert(
                cont_id,
                RowExtra {
                    answers: Some(GateAnswer {
                        run_id: wait_id,
                        choice: choice.to_string(),
                    }),
                    ..RowExtra::default()
                },
            );
        }

        let mut state = LedgerState::new();
        state.flow_order = FlowOrder::Grouped;
        state.flow_columns = true;
        state.set_extras(extras);
        state.set_runs(runs);

        assert_eq!(state.selected_waiting_group(), Some(("ship: slugify", 5)));

        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 16));
        let area = buf.area;
        state.render(&mut buf, area, &Theme::default(), 20_000);
        let text = all_text(&buf);
        assert!(text.contains("5 needs you"), "{text}");
        assert!(text.contains("Waiting for input 5"), "{text}");
        assert!(text.contains("5 waiting"), "{text}");
        assert!(text.contains("Recent outcomes 4"), "{text}");
        let recent_pos = text.find("Recent outcomes 4").expect("recent outcomes header");
        let ans6_pos = text.find("answered: Accept").expect("first answered row");
        let ans7_pos = text.find("answered: Retry").expect("second answered row");
        assert!(ans6_pos > recent_pos, "{text}");
        assert!(ans7_pos > recent_pos, "{text}");
    }

}
