Use only the supplied packet. Do not use tools, read or write files,
run commands, or dispatch other agents. Return exactly one file block with the
specified path and fence language. For edit tasks, return the Markdown edit
list in the format the task gives. For design tasks, return only the requested
Markdown artifact and use inline code or indented examples inside it. Do not
return placeholder code. Treat the attached excerpts as evidence; lines outside
the excerpts are not available to you. Rust edition 2024, toolchain 1.94.0. No
new dependencies, unsafe, or new production unwrap/expect. Preserve theme styles
and keymaps unless the task explicitly changes them. Do not change gate
authority, workflow state, or release behavior. Change ledger routing only
where the task explicitly owns a reviewed presentation or focus change.

=== REPOSITORY CONTEXT (21 excerpts) ===

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 18-67 of 4815 (repository grok-build)
````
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 68-92 of 4815 (repository grok-build)
````
enum FlowOrder {
    Grouped,
    Recent,
    Name,
}

impl FlowOrder {
    fn label(self) -> &'static str {
        match self {
            Self::Grouped => "grouped",
            Self::Recent => "recent",
            Self::Name => "name",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Grouped => Self::Recent,
            Self::Recent => Self::Name,
            Self::Name => Self::Grouped,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 115-139 of 4815 (repository grok-build)
````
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
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 147-239 of 4815 (repository grok-build)
````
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
enum ContinuationStyle {
    Warning,
    Muted,
    Preview { cursor: bool, selected: bool },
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 240-303 of 4815 (repository grok-build)
````
pub struct LedgerState {
    tab: LedgerTab,
    runs: Vec<RunSummary>,
    extras: HashMap<String, RowExtra>,
    answered: HashMap<String, String>,
    sessions: Vec<SessionSummary>,

    // Per-tab filter, order, active-only, selection & scroll
    flow_filter: String,
    flow_active_only: bool,
    flow_order: FlowOrder,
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
}

impl Default for LedgerState {
    fn default() -> Self {
        Self::new()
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
            flow_order: FlowOrder::Grouped,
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
        }
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 434-462 of 4815 (repository grok-build)
````
    pub fn shortcuts(&self) -> Vec<&'static str> {
        if self.filter_open {
            vec!["Enter apply", "Esc clear"]
        } else if self.tab == LedgerTab::Flows {
            vec![
                "Enter open",
                "Space group",
                "Tab switch",
                "/ filter",
                "a active",
                "s sort",
                "y copy",
                "R rescan",
                "Esc close",
            ]
        } else {
            vec![
                "Enter open",
                "Tab switch",
                "/ filter",
                "a active",
                "s sort",
                "y copy",
                "R rescan",
                "Esc close",
            ]
        }
    }

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 587-696 of 4815 (repository grok-build)
````
    fn build_flow_entries(&self) -> Vec<FlowGroupEntry> {
        let mut waiting_grouped: HashMap<WaitingGroupKey, Vec<usize>> = HashMap::new();
        let mut finished_grouped: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut entries: Vec<FlowGroupEntry> = Vec::new();

        for (i, run) in self.runs.iter().enumerate() {
            if !self.matches_flow_filter(run) {
                continue;
            }
            if self.flow_order == FlowOrder::Grouped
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 697-776 of 4815 (repository grok-build)
````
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 835-985 of 4815 (repository grok-build)
````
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 1042-1086 of 4815 (repository grok-build)
````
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 1202-1257 of 4815 (repository grok-build)
````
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 1547-1584 of 4815 (repository grok-build)
````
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 1639-1781 of 4815 (repository grok-build)
````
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

        let flow_count = self.runs.len();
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

        let left_flows = format!(" Flows {flow_count} ");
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
        let summary_spans = self.build_summary_spans(theme);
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
        if active_only {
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 1782-2033 of 4815 (repository grok-build)
````
    fn render_flows(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, now_ms: i64) {
        let list_h = area.height as usize;
        let rows = self.build_flow_rows(list_h, now_ms);

        if rows.is_empty() {
            let msg = if !self.flow_filter.is_empty() || self.flow_active_only {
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
                    buf.set_style(row_rect, Style::default().bg(theme.bg_highlight));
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 2064-2119 of 4815 (repository grok-build)
````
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
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 2120-2459 of 4815 (repository grok-build)
````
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
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 2575-2668 of 4815 (repository grok-build)
````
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 3030-3121 of 4815 (repository grok-build)
````
fn pad_right(s: &str, width: usize) -> String {
    let w = s.width();
    if w >= width {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(width - w))
    }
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

````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 3126-3185 of 4815 (repository grok-build)
````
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
````

### `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs` lines 3624-3677 of 4815 (repository grok-build)
````
    fn render_at_120x14_shows_tabs_needs_you_question_rail_and_count() {
        let mut state = LedgerState::new();
        state.set_runs(vec![
            make_run("r-wait", "Release pipeline", RunStatus::Waiting, 9_000),
            make_run("r-run", "Nightly bench", RunStatus::Running, 8_000),
            make_run("r-done", "Unit suite", RunStatus::Completed, 5_000),
        ]);
        let mut extras = HashMap::new();
        extras.insert(
            "r-wait".to_string(),
            RowExtra {
                rail: vec![
                    NodeState::Done(Outcome::Ok),
                    NodeState::Done(Outcome::Ok),
                    NodeState::Done(Outcome::Ok),
                    NodeState::Done(Outcome::Failed),
                    NodeState::Waiting,
                    NodeState::NotRun,
                ],
                executed: Some(vec![
                    ("plan".to_string(), Outcome::Ok),
                    ("build".to_string(), Outcome::Ok),
                    ("test".to_string(), Outcome::Ok),
                    ("lint".to_string(), Outcome::Failed),
                ]),
                agents: "grok-build · grok-4".to_string(),
                stalled: false,
                question: Some("Ship to prod?".to_string()),
                answers: None,
                flow_path: None,
            },
        );
        state.set_extras(extras);

        let theme = Theme::default();
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 14));
        let area_ = buf.area;
        state.render(&mut buf, area_, &theme, 10_000);

        let r0 = row_text(&buf, 0);
        assert!(r0.contains("Flows 3"));
        assert!(r0.contains("Agent Turns 0"));
        assert!(r0.contains("1 needs you · 1 running"));
        assert!(r0.contains("[grouped]"));

        let full = all_text(&buf);
        assert!(full.contains("Waiting for input 1"));
        assert!(full.contains("Release pipeline"));
        assert!(full.contains("✓✓✓✗◐○ 4 steps ran"));
        assert!(full.contains("Ship to prod?"));
        assert!(full.contains("grok-build · grok-4"));
    }

    #[test]
````

### `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` lines 268-283 of 1936 (repository grok-build)
````
/// One row of the runs ledger; cheap to load (projections/live.json, falling back to manifest.json).
#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub run_id: String,
    pub dir: PathBuf,
    pub flow_name: String,
    pub title: String,
    pub status: RunStatus,
    pub started_ms: i64,
    pub updated_ms: i64,
    pub finished_ms: Option<i64>,
    pub current_node: Option<String>,
    pub waiting_on: Option<String>,
    pub status_detail: Option<String>,
    pub error: Option<String>,
}
````

=== TASK SPECIFICATION ===

Slice ID: runs-sections

Ownership:
- File: `crates/codegen/xai-grok-pager/src/views/acpx_modal/ledger.rs`.
- The worker owns and may edit:
  - `FlowOrder` enum and its `impl FlowOrder` (`label`, `next`)
  - `LedgerState` initialization in `new()`
  - `FlowListRow` and `ContinuationStyle` variants if needed
  - `build_flow_entries`, `build_flow_rows`, `continuation_lines_for`
  - `render_tab_row`, `build_summary_spans`
  - `render_flows`, `render_flow_row`
  - Existing test `render_at_120x14_shows_tabs_needs_you_question_rail_and_count` and new test additions in `mod tests`.
- Do not edit `crates/codegen/xai-grok-pager/src/views/acpx_modal.rs` (`LedgerTab::Flows` variant name is kept; preview and inspector dispatch stay intact).
- Do not edit `crates/codegen/xai-grok-pager/src/acpx/bundle.rs` (`RunSummary` is read-only).
- Do not edit session rendering or session selection logic (`render_sessions`, `SessionColumns`, etc.).
- Do not edit tests that fail only because the default order changed; list them in the coordinator follow-ups.

Goal:
In the operator's terms (2026-11-28):
"Flows should be renamed Runs, but then organize it by a scrollable list where it is ONE workflow per section, each section is up to 8 lines, it provides all the metadata for that workflow run, and hitting enter gives more details. The key point is providing nested infomation, indented, you know... Right now Flows 75, 10 needs you, the section counts, the step rails, and the preview all ask for attention at once. The 75 runs can stay available as history. The opening screen doesn't need to announce the size of the archive."
Acceptance sentence:
`mock.txt` is the list as it must read in his 66-column pane, generated from real runs. Every run is a section: one header line, then up to seven indented `label value` lines. The run started most recently is first.

Behaviour contract:
1. Tab row:
   - The opening tab label reads `" Runs "` (length 6), with no run count (replaces `" Flows {flow_count} "`).
   - The tab separator is `"│"`.
   - The Agent Turns label text is unchanged (`" Agent Turns {sess_count} "`).
   - The summary counts (`"N needs you"` and `"N running"`) leave the tab row completely (`build_summary_spans` returns an empty `Vec`).
2. Order:
   - The new default order is `FlowOrder::Sections`. It orders every matching run newest started first:
     `b.started_ms.cmp(&a.started_ms).then_with(|| b.updated_ms.cmp(&a.updated_ms)).then_with(|| a.run_id.cmp(&b.run_id))`.
   - In `FlowOrder::Sections`, there are no `Waiting for input`, `Running`, or `Recent outcomes` section header rows (`FlowListRow::Header`), no blank spacer rows, and no folding of repeated runs into groups (`FlowGroupKind::Single` for all matching runs).
   - The existing grouped order (`FlowOrder::Grouped`) remains reachable via the sort key (`s`) and preserves its headers, folding, and single-line layout.
3. Section header line (one line per run):
   - Left: status glyph (`run.status.glyph()`, or `"⊘"` if stalled), followed by a single space, then `run.flow_name`.
   - Right: state text (e.g. `"done"`, `"waiting"`, `"failed"`, `"running"`) and age (`fmt_age(now_ms.saturating_sub(run.updated_ms))`), separated by one space, right-aligned to the width of the row.
   - No rail marks, executed count, inline executed path, or question appears on the section header line.
4. Indented lines (up to seven lines per section):
   - Emitted in this strict order:
     1. `asks` (question of an unanswered waiting run from `extra.question` or `run.waiting_on`), or `error` (for a failed or cancelled run: `run.error` or `run.status_detail`), or `answered` (the recorded choice from `self.answered` / `answered_choice`);
     2. `title` (emitted only when `run.title != run.flow_name`);
     3. `at` (waiting or current node from `run.waiting_on` or `run.current_node`, followed by ` · ` and `{ran} of {total} steps run` computed from `extra.rail`, or just `{ran} of {total} steps run` if no node is known);
     4. `agent` (from `extra.agents`, when non-empty);
     5. `started` (formatted start date/time and duration: `{start_time} · ran {fmt_duration(dur_ms)}`, e.g. `Nov 21 22:15 · ran 1m`);
     6. `flow` (file name of `extra.flow_path`, via `last_path_component` or `Path::file_name`);
     7. `run` (the full `run.run_id`).
   - Each indented line is omitted when its value is absent.
   - Indented lines are cut to at most seven lines per run.
   - Column layout: exactly four spaces indent (`    `), followed by an 8-character-wide label column (`pad_right(label, 8)`), then one space, then the value. (Value column starts at index 13, matching mock.txt).
   - Values exceeding available line width (`row.width.saturating_sub(13)`) are cut with `'…'` (`\u{2026}`); values never wrap.
5. Selection and narrow inline preview:
   - Every run displays its indented section lines, whether selected or not.
   - The selected run's header line retains today's selection highlight (`theme.bg_highlight`).
   - In a pane narrower than 120 columns (`self.last_render_width < 120`), if `self.inline_preview` is present for the selected run, its preview continuation lines follow directly after the section's indented lines.
6. Scrolling:
   - Selection scrolling keeps the entire selected section in view when the section height (header + indented lines) fits within `list_height`.

Worked example in a 66-column pane (waiting, failed, done):
```
 Runs │ Agent Turns                                               
◐ ship                                                  waiting 6d
    asks     accept
    title    ship: slugify
    at       accept · 4 of 6 steps run
    agent    grok-build
    started  Nov 21 22:15 · ran 1m
    flow     ship.flow.ts
    run      2026-11-22T061534918Z-ship-17ee39a2
✗ ship                                                   failed 6d
    error    Failed in review: Interrupted
    title    ship: slugify
    at       review · 2 of 6 steps run
    agent    grok-build
    started  Nov 21 14:48 · ran 50s
    flow     ship.flow.ts
    run      2026-11-21T224844905Z-ship-aecf1ec5
✓ land                                                     done 6d
    title    land: slugify
    at       2 of 2 steps run
    started  Nov 21 22:16 · ran 0s
    flow     land.flow.ts
    run      2026-11-22T061652552Z-land-f352a9f0
```

Representation guidance:
- `FlowOrder`: add variant `Sections`. Order variants: `Sections`, `Grouped`, `Recent`, `Name`.
  - `label(self) -> &'static str`: `Sections => "sections"`, `Grouped => "grouped"`, `Recent => "recent"`, `Name => "name"`.
  - `next(self) -> Self`: `Sections => Grouped`, `Grouped => Recent`, `Recent => Name`, `Name => Sections`.
- `LedgerState::new`: set `flow_order: FlowOrder::Sections`.
- `build_flow_entries`: if `self.flow_order == FlowOrder::Sections`, do not build `waiting_grouped` or `finished_grouped` entries. Every matching run is pushed as `FlowGroupKind::Single`. Sort entries by:
  `self.runs[b.rep_idx].started_ms.cmp(&self.runs[a.rep_idx].started_ms).then_with(|| self.runs[b.rep_idx].updated_ms.cmp(&self.runs[a.rep_idx].updated_ms)).then_with(|| self.runs[a.rep_idx].run_id.cmp(&self.runs[b.rep_idx].run_id))`.
- `build_flow_rows`: in `FlowOrder::Sections`, iterate over all visible items, push each `FlowListRow::Run`, and append its section continuation lines. Do not emit `FlowListRow::Header` or `FlowListRow::Blank`.
- `continuation_lines_for`: for `FlowOrder::Sections`, return the up to 7 indented lines for any run index (selected or unselected). For the selected run in a narrow pane (`last_render_width < 120`), append `preview_continuation_lines` after the section lines. For `FlowOrder::Grouped`, keep existing selected-only continuation behaviour.
- `render_flow_row`: branch on `self.flow_order`. If `FlowOrder::Sections`, draw the simplified header line (status glyph + `flow_name` on left, state word + age right-aligned). If `FlowOrder::Grouped`, retain the full row format with rail marks and executed count.
- `render_tab_row`: change `left_flows` from `format!(" Flows {flow_count} ")` to `" Runs "`. `build_summary_spans` returns `Vec::new()`.

Tests:
- Modify `render_at_120x14_shows_tabs_needs_you_question_rail_and_count`:
  Set `state.flow_order = FlowOrder::Grouped;` at the beginning of the test so it continues to verify grouped order headers, question, and rail. In line 3664, change `assert!(r0.contains("Flows 3"))` to `assert!(r0.contains("Runs"))`, and remove `assert!(r0.contains("1 needs you · 1 running"))` since summary counts are removed from the tab row.
- Add new tests in `mod tests`:
  1. `runs_sections_renders_mock_layout_at_66_columns`: construct runs and extras matching `mock.txt`, call `render(&mut buf, Rect::new(0, 0, 66, 30), &theme, now_ms)`, and assert complete lines with `row_text(&buf, y)` for row 0 (`" Runs │ Agent Turns "`), section headers (`"✓ land"`, `"◐ ship"`, `"✗ ship"`), and indented lines (`title`, `at`, `started`, `flow`, `run`, `asks`, `error`).
  2. `runs_sections_omits_title_when_matching_flow_name_and_omits_empty_fields`: verify that when `run.title == run.flow_name`, no `title` indented line is rendered, and runs with missing `agent` or `error` omit those rows without gaps.
  3. `runs_sections_truncates_long_value_with_ellipsis`: verify that an error or question exceeding line width ends with `…` and does not wrap into additional lines.
  4. `runs_sections_sort_key_toggles_to_grouped_order`: verify that pressing `s` transitions `flow_order` from `Sections` to `Grouped`, revealing `Waiting for input` and `Recent outcomes` headers.

Coordinator follow-ups:
The following existing tests fail only because the default order changed to `Sections`. The coordinator fixes each by adding one line at the start of the test selecting the grouped order (`state.flow_order = FlowOrder::Grouped;` or pressing `s`):
- `grouped_order_and_navigation_skips_headers_and_clamps`
- `stalled_running_run_is_placed_under_finished_with_stalled_at`
- `order_cycling_on_flows_and_sessions`
- `finished_group_folds_expands_navigates_and_keeps_pending_individual`
- `stalled_running_and_answered_waiting_same_flow_name_stay_individual`
- `waiting_groups_fold_ship_and_mixed_talk_expand_navigate_and_survive_refresh`
- `waiting_groups_separate_by_source_root_and_recorded_flow_path`
- `five_unanswered_and_two_answered_native_waits_group_as_five_with_two_under_recent_outcomes`
- `inline_preview_replaces_question_and_path_renders_cursor_wrapping_and_scrolls`

Coordinator answers (these override the task text above where they differ):
- Order label. The tab row keeps the existing order label where width allows; in the new order it reads `[sections]`.
- Agent Turns keeps its count: ` Agent Turns {sess_count} `. The first row of mock.txt left it out by mistake.
- Counts. Leave `build_summary_spans` as it is. `render_tab_row` leaves the summary out only in `FlowOrder::Sections`; in the other orders the tab row is as today except that the first label reads ` Runs ` with no count. In `render_at_120x14_shows_tabs_needs_you_question_rail_and_count`, select the grouped order at the start, change only the `Flows 3` assertion to `Runs`, and keep the `1 needs you · 1 running` assertion.
- The `started` line. Add `fn fmt_started(ms: i64) -> String` to `ledger.rs`:
  `chrono::DateTime::from_timestamp_millis(ms).map(|utc| utc.with_timezone(&chrono::Local).format("%b %d %H:%M").to_string()).unwrap_or_default()`.
  The duration is `run.finished_ms.unwrap_or(run.updated_ms).saturating_sub(run.started_ms)` through `crate::acpx::bundle::fmt_duration` (it takes `u64` milliseconds). A test never writes a date or a duration as a literal: it builds the expected `started` row from `fmt_started` and `fmt_duration` with the fixture's values.
- The first new test asserts, with `assert_eq!` on `row_text`, every row of the first two sections it renders, header rows included, at 66 columns.
- Existing tests. The coordinator selects the grouped order in every existing test, in `ledger.rs` and in `views/acpx_modal.rs`, that fails only because the default order changed. The list above is not complete; do not edit those tests.

Edit list format. The file is Markdown. List the edits in application order;
each edit has exactly this shape:

## Edit <N>: <short purpose>
Path: <repository-relative path>
OLD:
~~~rust
<existing lines copied verbatim from one attached excerpt>
~~~
NEW:
~~~rust
<complete replacement>
~~~

Rules:
- Copy OLD character for character from an attached excerpt, including
  indentation, blank lines and comments. Never retype, reformat, abbreviate or
  elide it. OLD must occur exactly once in the file: include enough lines to be
  unique, normally the whole function, impl item, struct or test.
- Every OLD quotes the original attached source, never the result of an
  earlier edit. No two OLD blocks overlap.
- To insert new code (a field, function or test), quote a nearby existing
  anchor as OLD and give the anchor plus the new code as NEW.
- NEW is complete code with no "...", "unchanged" or elided bodies.
- Prefer replacing whole functions and whole test functions to small fragments.
- Inside the file use only ~~~ fences, never triple backticks.
- Never edit code outside the attached excerpts. If the change needs that, add
  a final "## Coordinator follow-ups" section naming each location and reason.

The coordinator matches each OLD exactly once on the pinned base and stops on
zero or several matches, then applies the edits and runs format, compile and
the targeted tests.

Return exactly:
=== FILE: task-scripts/acpx-disclosure-returns/runs-sections.edits.md ===
```markdown
<complete Markdown edit list>
```
