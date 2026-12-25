use std::collections::HashSet;
use std::path::{Path, PathBuf};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use serde_json::Value;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::acpx::bundle::{
    self, AgentSettings, FlowEdge, NodeKind, NodeState, Outcome, Run, RunStatus, Step, fmt_duration,
};
use crate::acpx::step_digest::{
    self, StepVerdict, digest_step_files, effective_outcome, extract_step_validations,
    extract_step_verdict, non_zero_exit_code, step_attempt_budget, step_failure_reason,
    step_time_budget,
};
use crate::acpx::step_agents::{self, AgentStatus, StepAgent};
use crate::render::line_utils::truncate_str;
use crate::theme::Theme;
use crate::views::traces_modal::fmt_age;

/// What the right-hand panel shows.
#[derive(Debug, Clone, PartialEq)]
pub enum DetailTarget {
    Run,          // overview of the whole run
    Step(usize),  // index into run.steps: one finished attempt
    Node(String), // a node id with no step record: running, or not run (rarely: waiting without a step)
}

#[derive(Debug, Clone, PartialEq)]
struct CacheKey {
    run_dir: PathBuf,
    target: DetailTarget,
    width: u16,
    updated_ms: i64,
    steps_len: usize,
    events_len: usize,
    events_file_len: Option<u64>,
    answered: Option<String>,
    /// The step's agents as drawn: a new line, a new age or a new agent draws the list again.
    agents: Vec<String>,
}

#[derive(Debug, Clone)]
struct CopyUnit {
    start: usize,
    end: usize,
    text: String,
}

/// Rows `start..end` draw one conversation tool call (its header, then its output when expanded).
#[derive(Debug, Clone)]
struct ToolSpan {
    start: usize,
    end: usize,
    id: String,
}

/// Rows `start..end` draw one agent the step started.
#[derive(Debug, Clone)]
struct AgentSpan {
    start: usize,
    end: usize,
    agent: StepAgent,
}

#[derive(Debug, Default)]
struct Rows {
    lines: Vec<Line<'static>>,
    units: Vec<CopyUnit>,
    tools: Vec<ToolSpan>,
    agents: Vec<AgentSpan>,
}

impl Rows {
    fn new() -> Self {
        Self::default()
    }

    fn push_unit(&mut self, rows: Vec<Line<'static>>, text: String) {
        if rows.is_empty() {
            return;
        }
        let start = self.lines.len();
        self.lines.extend(rows);
        let end = self.lines.len();
        self.units.push(CopyUnit { start, end, text });
    }

    fn append_rows(&mut self, other: Rows) {
        let offset = self.lines.len();
        self.lines.extend(other.lines);
        for mut unit in other.units {
            unit.start += offset;
            unit.end += offset;
            self.units.push(unit);
        }
        for mut tool in other.tools {
            tool.start += offset;
            tool.end += offset;
            self.tools.push(tool);
        }
        for mut agent in other.agents {
            agent.start += offset;
            agent.end += offset;
            self.agents.push(agent);
        }
    }

    fn agent_at(&self, row: usize) -> Option<&AgentSpan> {
        self.agents.iter().find(|a| a.start <= row && row < a.end)
    }

    fn tool_at(&self, row: usize) -> Option<&ToolSpan> {
        self.tools.iter().find(|t| t.start <= row && row < t.end)
    }

    fn unit_at(&self, row: usize) -> Option<&CopyUnit> {
        let idx = self.units.partition_point(|u| u.end <= row);
        self.units
            .get(idx)
            .filter(|u| u.start <= row && row < u.end)
    }

    fn copy_range(&self, start_row: usize, end_row: usize) -> String {
        if self.lines.is_empty() || start_row > end_row {
            return String::new();
        }
        let last = end_row.min(self.lines.len() - 1);
        let mut out = Vec::new();
        let mut row = start_row.min(last);
        while row <= last {
            if let Some(unit) = self.unit_at(row) {
                out.push(unit.text.clone());
                row = unit.end;
            } else {
                out.push(line_plain_text(&self.lines[row]));
                row += 1;
            }
        }
        out.join("\n")
    }

    fn copy_all(&self) -> String {
        if self.lines.is_empty() {
            String::new()
        } else {
            self.copy_range(0, self.lines.len() - 1)
        }
    }
}

impl std::ops::Deref for Rows {
    type Target = Vec<Line<'static>>;

    fn deref(&self) -> &Self::Target {
        &self.lines
    }
}

impl std::ops::DerefMut for Rows {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.lines
    }
}

impl IntoIterator for Rows {
    type Item = Line<'static>;
    type IntoIter = std::vec::IntoIter<Line<'static>>;

    fn into_iter(self) -> Self::IntoIter {
        self.lines.into_iter()
    }
}

impl<'a> IntoIterator for &'a Rows {
    type Item = &'a Line<'static>;
    type IntoIter = std::slice::Iter<'a, Line<'static>>;

    fn into_iter(self) -> Self::IntoIter {
        self.lines.iter()
    }
}

fn line_plain_text(line: &Line<'_>) -> String {
    let mut text = String::new();
    for span in &line.spans {
        text.push_str(span.content.as_ref());
    }
    text.trim_end().to_string()
}

fn source_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        vec![""]
    } else {
        text.lines().collect()
    }
}

pub struct DetailPanel {
    cache_key: Option<CacheKey>,
    /// The picked choice of an answered gate; `Some("")` when it was answered
    /// but the choice is unknown. `None` while the gate is open.
    answered: Option<String>,
    last_target: Option<(PathBuf, DetailTarget)>,
    lines: Rows,
    scroll: usize,
    tail_follow: bool,
    last_height: usize,
    focused: bool,
    cursor: usize,
    visual_anchor: Option<usize>,
    /// Conversation tool calls (by `toolCallId`) the user expanded to show their output.
    expanded: HashSet<String>,
    /// After a fold toggle, the cursor lands back on this tool's header once the rows are rebuilt.
    refocus_tool: Option<String>,
    /// The agent the cursor was last on, by its key: the one picked while the pane is not focused.
    agent_key: Option<String>,
    /// The agents were asked for before the pane had drawn them: the next draw puts the cursor there.
    want_agents: bool,
}

impl Default for DetailPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl DetailPanel {
    pub fn new() -> Self {
        Self {
            cache_key: None,
            answered: None,
            last_target: None,
            lines: Rows::new(),
            scroll: 0,
            tail_follow: false,
            last_height: 0,
            focused: false,
            cursor: 0,
            visual_anchor: None,
            expanded: HashSet::new(),
            refocus_tool: None,
            agent_key: None,
            want_agents: false,
        }
    }

    /// The agent under the cursor, which Enter opens.
    pub fn cursor_agent(&self) -> Option<&StepAgent> {
        if !self.focused {
            return None;
        }
        self.lines.agent_at(self.cursor).map(|span| &span.agent)
    }

    /// Put the cursor on the agent picked last, else on the first one. False when the step has none.
    pub fn focus_agents(&mut self) -> bool {
        let Some(span) = self.picked_agent().cloned() else {
            self.want_agents = true;
            return false;
        };
        self.tail_follow = false;
        self.visual_anchor = None;
        self.cursor = span.start;
        self.agent_key = Some(span.agent.key);
        self.ensure_cursor_visible(self.last_height);
        true
    }

    /// The mouse row `row` of the pane is on an agent: pick it. Some(true) when it was already the picked one.
    pub fn click_agent(&mut self, row: usize) -> Option<bool> {
        let span = self.lines.agent_at(self.scroll + row)?.clone();
        let again = self.focused && self.visual_anchor.is_none() && self.lines.agent_at(self.cursor).is_some_and(|at| at.start == span.start);
        self.agent_key = Some(span.agent.key);
        self.set_focused(true);
        self.visual_anchor = None;
        self.cursor = span.start;
        self.ensure_cursor_visible(self.last_height);
        Some(again)
    }

    pub fn picked_key(&self) -> Option<&str> {
        self.agent_key.as_deref()
    }

    /// Put the cursor on this agent at the next draw.
    pub fn pick(&mut self, key: &str) {
        self.agent_key = Some(key.to_string());
        self.want_agents = true;
    }

    fn picked_agent(&self) -> Option<&AgentSpan> {
        let agents = &self.lines.agents;
        self.agent_key
            .as_ref()
            .and_then(|key| agents.iter().find(|span| &span.agent.key == key))
            .or_else(|| agents.first())
    }

    /// Enter/Space on a focused conversation tool row (or inside its output) folds or unfolds it.
    pub fn toggle_fold(&mut self) -> bool {
        if !self.focused || self.lines.is_empty() {
            return false;
        }
        let Some(id) = self.lines.tool_at(self.cursor).map(|t| t.id.clone()) else {
            return false;
        };
        if !self.expanded.remove(&id) {
            self.expanded.insert(id.clone());
        }
        self.visual_anchor = None;
        self.tail_follow = false;
        self.refocus_tool = Some(id);
        self.cache_key = None;
        true
    }

    /// Whether the focused cursor sits on a conversation tool row, so Enter/Space would fold it.
    pub fn cursor_on_tool(&self) -> bool {
        self.focused && self.lines.tool_at(self.cursor).is_some()
    }

    /// Tell the panel whether the run's gate has been answered, and with what.
    pub fn set_answered(&mut self, answered: Option<&str>) {
        if self.answered.as_deref() != answered {
            self.answered = answered.map(str::to_string);
        }
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn is_visual(&self) -> bool {
        self.focused && self.visual_anchor.is_some()
    }

    pub fn set_focused(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if !focused {
            self.visual_anchor = None;
            return;
        }
        self.tail_follow = false;
        if self.lines.is_empty() {
            self.cursor = 0;
            return;
        }
        if !self.lines.agents.is_empty() {
            self.focus_agents();
            return;
        }
        let max_row = self.lines.len() - 1;
        self.cursor = self.cursor.min(max_row);
        if self.last_height > 0 {
            let top = self.scroll.min(max_row);
            let bottom = (top + self.last_height - 1).min(max_row);
            if self.cursor < top || self.cursor > bottom {
                self.cursor = top;
            }
        }
    }

    pub fn page_step(&self) -> isize {
        if self.last_height > 1 {
            (self.last_height - 1) as isize
        } else if self.last_height == 1 {
            1
        } else {
            15
        }
    }

    pub fn move_cursor(&mut self, delta: isize) -> bool {
        if self.lines.is_empty() || delta == 0 {
            return false;
        }
        let max_row = self.lines.len() - 1;
        let cur = self.cursor.min(max_row);
        let mut next = if delta < 0 {
            cur.saturating_sub(delta.unsigned_abs())
        } else {
            cur.saturating_add(delta as usize).min(max_row)
        };
        // An agent is one stop, however many rows it has. A range still goes by lines.
        if self.visual_anchor.is_none() {
            if let Some(span) = self.lines.agent_at(cur).filter(|_| delta.unsigned_abs() == 1) {
                next = if delta < 0 { span.start.saturating_sub(1) } else { span.end.min(max_row) };
            }
            if let Some(span) = self.lines.agent_at(next) {
                next = span.start;
            }
        }
        self.tail_follow = false;
        let moved = next != self.cursor;
        self.cursor = next;
        if let Some(span) = self.lines.agent_at(next) {
            self.agent_key = Some(span.agent.key.clone());
        }
        self.ensure_cursor_visible(self.last_height);
        moved
    }

    pub fn move_to_top(&mut self) -> bool {
        self.move_cursor(isize::MIN / 2)
    }

    /// Bottom row; new live text keeps the cursor there until it moves away.
    pub fn move_to_bottom(&mut self) -> bool {
        let was_following = self.tail_follow;
        let moved = self.move_cursor(isize::MAX / 2);
        self.tail_follow = !self.lines.is_empty() && self.visual_anchor.is_none();
        moved || self.tail_follow != was_following
    }

    pub fn toggle_visual(&mut self) -> bool {
        if self.lines.is_empty() {
            return false;
        }
        self.tail_follow = false;
        if self.visual_anchor.is_some() {
            self.visual_anchor = None;
        } else {
            self.visual_anchor = Some(self.cursor.min(self.lines.len() - 1));
        }
        true
    }

    pub fn handle_esc(&mut self) -> bool {
        if !self.focused {
            return false;
        }
        if self.visual_anchor.is_some() {
            self.visual_anchor = None;
        } else {
            self.focused = false;
        }
        true
    }

    pub fn copy_selection(&self) -> Option<String> {
        let (start, end) = self.selected_range()?;
        Some(self.lines.copy_range(start, end))
    }

    pub fn copy_all(&self) -> Option<String> {
        if self.lines.is_empty() {
            None
        } else {
            Some(self.lines.copy_all())
        }
    }

    fn selected_range(&self) -> Option<(usize, usize)> {
        if !self.focused || self.lines.is_empty() {
            return None;
        }
        let max_row = self.lines.len() - 1;
        let cur = self.cursor.min(max_row);
        match self.visual_anchor {
            Some(anchor) => {
                let a = anchor.min(max_row);
                Some((a.min(cur), a.max(cur)))
            }
            None => match self.lines.agent_at(cur) {
                Some(span) => Some((span.start, span.end - 1)),
                None => Some((cur, cur)),
            },
        }
    }

    fn ensure_cursor_visible(&mut self, height: usize) {
        if height == 0 || self.lines.is_empty() {
            return;
        }
        let max_row = self.lines.len() - 1;
        self.cursor = self.cursor.min(max_row);
        let max_scroll = self.max_scroll(height);
        self.scroll = self.scroll.min(max_scroll);
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll + height {
            self.scroll = self.cursor + 1 - height;
        }
        self.scroll = self.scroll.min(max_scroll);
    }

    pub fn scroll(&mut self, delta: isize) -> bool {
        if delta == 0 {
            return false;
        }
        let max_scroll = self.max_scroll(self.last_height);
        let cur = self.scroll.min(max_scroll);
        let next = if delta < 0 {
            cur.saturating_sub(delta.unsigned_abs())
        } else {
            cur.saturating_add(delta as usize).min(max_scroll)
        };
        if delta < 0 && next < cur {
            self.tail_follow = false;
        }
        if next >= max_scroll && delta > 0 {
            self.tail_follow = true;
        }
        let moved = next != self.scroll;
        self.scroll = next;
        moved
    }

    fn max_scroll(&self, height: usize) -> usize {
        if height == 0 {
            self.lines.len().saturating_sub(1)
        } else {
            self.lines.len().saturating_sub(height)
        }
    }

    pub fn render(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        run: &Run,
        target: &DetailTarget,
        theme: &Theme,
        now_ms: i64,
    ) {
        if area.width < 10 || area.height == 0 {
            return;
        }
        self.last_height = area.height as usize;

        let target_pair = (run.summary.dir.clone(), target.clone());
        let target_changed = self.last_target.as_ref() != Some(&target_pair);
        // The running step the pane shows has just finished: the same agents, now of a recorded attempt.
        let step_finished = matches!(
            (&self.last_target, target),
            (Some((dir, DetailTarget::Node(id))), DetailTarget::Step(i))
                if *dir == run.summary.dir && run.steps.get(*i).is_some_and(|step| &step.node_id == id)
        ) && !self.lines.agents.is_empty();
        if target_changed && step_finished {
            self.last_target = Some(target_pair);
        } else if target_changed {
            self.last_target = Some(target_pair);
            self.agent_key = None;
            let is_running_node = matches!(
                target,
                DetailTarget::Node(id) if run.node_state(id) == NodeState::Running
            );
            self.tail_follow = is_running_node;
            self.scroll = 0;
            self.cursor = 0;
            self.visual_anchor = None;
            self.expanded.clear();
            self.refocus_tool = None;
        }

        let events_file_len = conversation_file_len(run, target);
        let agents = target_agents(run, target);
        let key = CacheKey {
            run_dir: run.summary.dir.clone(),
            target: target.clone(),
            width: area.width,
            updated_ms: run.summary.updated_ms,
            steps_len: run.steps.len(),
            events_len: run.events.len(),
            events_file_len,
            answered: self.answered.clone(),
            agents: step_agents::stamp(&agents, now_ms),
        };

        if self.cache_key.as_ref() != Some(&key) {
            let had_agents = !target_changed && !self.lines.agents.is_empty();
            let on_agent = self
                .lines
                .agent_at(self.cursor)
                .filter(|_| !target_changed || step_finished)
                .map(|span| (span.agent.key.clone(), self.cursor - span.start));
            self.lines = build_lines(
                run,
                target,
                self.answered.as_deref(),
                (area.width as usize).saturating_sub(3),
                theme,
                now_ms,
                &self.expanded,
            );
            self.cache_key = Some(key);
            // The rows above an agent come and go; the cursor stays on the agent.
            if let Some((key, row)) = on_agent
                && let Some(span) = self.lines.agents.iter().find(|span| span.agent.key == key)
            {
                self.cursor = (span.start + row).min(span.end - 1);
            }
            // The list is at the top of the pane, and following text would scroll it away.
            if !had_agents && !step_finished && !self.lines.agents.is_empty() && self.tail_follow {
                self.tail_follow = false;
                self.scroll = 0;
                if self.focused {
                    self.want_agents = true;
                }
            }
        }
        if std::mem::take(&mut self.want_agents) && self.focused && !self.lines.agents.is_empty() {
            self.focus_agents();
        }
        if let Some(id) = self.refocus_tool.take() {
            if let Some(span) = self.lines.tools.iter().find(|t| t.id == id) {
                self.cursor = span.start;
            }
        }

        let max_scroll = self.max_scroll(area.height as usize);
        if self.lines.is_empty() {
            self.cursor = 0;
            self.visual_anchor = None;
        } else {
            let last_row = self.lines.len() - 1;
            self.cursor = self.cursor.min(last_row);
            if let Some(anchor) = self.visual_anchor.as_mut() {
                *anchor = (*anchor).min(last_row);
            }
        }
        if self.focused {
            if self.tail_follow {
                self.cursor = self.lines.len().saturating_sub(1);
            }
            self.ensure_cursor_visible(area.height as usize);
        } else if self.tail_follow {
            self.scroll = max_scroll;
        } else if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }

        let height = area.height as usize;
        let total = self.lines.len();
        let needs_scrollbar = total > height;
        let text_width = area.width.saturating_sub(3);
        let highlight = self.selected_range();

        for row in 0..height {
            let line_idx = self.scroll + row;
            let y = area.y + row as u16;
            if let Some(line) = self.lines.get(line_idx) {
                buf.set_line(area.x + 2, y, line, text_width);
            }
            if highlight.is_some_and(|(s, e)| line_idx >= s && line_idx <= e) {
                let hl_style = Style::default().bg(theme.bg_highlight);
                for x in area.x..area.x + area.width {
                    buf[(x, y)].set_style(hl_style);
                }
                // A fold or tool row begins with its own ▸ or ▾, so the bar alone marks it.
                let own_marker = self.lines.get(line_idx).is_some_and(|line| {
                    line.spans
                        .iter()
                        .flat_map(|span| span.content.chars())
                        .next()
                        .is_some_and(|first| matches!(first, '▸' | '▾'))
                });
                let mark = if own_marker {
                    " "
                } else if line_idx == self.cursor {
                    "▸"
                } else {
                    "│"
                };
                buf.set_stringn(
                    area.x,
                    y,
                    mark,
                    1,
                    Style::default().fg(theme.text_primary).bg(theme.bg_highlight),
                );
            }
        }

        if needs_scrollbar && area.width >= 1 {
            let sb_x = area.x + area.width - 1;
            let thumb_h = ((height * height) / total).max(1).min(height);
            let max_top = height.saturating_sub(thumb_h);
            let thumb_top = if max_scroll == 0 {
                0
            } else {
                (self.scroll * max_top) / max_scroll
            };
            let sb_style = Style::default().fg(theme.gray_dim);
            for r in 0..thumb_h {
                let y = area.y + (thumb_top + r) as u16;
                if y < area.y + area.height {
                    buf.set_stringn(sb_x, y, "█", 1, sb_style);
                }
            }
        }
    }
}

/// The agents the shown step started: of the finished attempt, or of the attempt running now.
fn target_agents(run: &Run, target: &DetailTarget) -> Vec<StepAgent> {
    match target {
        DetailTarget::Run => Vec::new(),
        DetailTarget::Step(i) => match run.steps.get(*i) {
            Some(step) => step_agents::of_attempt(&step_agents::load(run), &step.attempt_id),
            None => Vec::new(),
        },
        DetailTarget::Node(id) => step_agents::of_live_node(&step_agents::load(run), run, id),
    }
}

/// The step's agents: a mark, the name, how long since it last wrote, and under it the last thing it said.
fn push_agents(out: &mut Rows, agents: &[StepAgent], width: usize, theme: &Theme, now_ms: i64) {
    if agents.is_empty() {
        return;
    }
    let title = if agents.len() == 1 { "Agent".to_string() } else { format!("Agents ({})", agents.len()) };
    push_section_rule(out, &title, width, theme);
    for agent in agents {
        let color = match agent.status {
            AgentStatus::Running => theme.accent_running,
            AgentStatus::Completed => theme.accent_success,
            AgentStatus::Failed => theme.accent_error,
            AgentStatus::Stopped => theme.gray,
        };
        let start = out.lines.len();
        out.push(title_row_right(agent.status.glyph(), color, &agent.label, &agent.age(now_ms), width, theme));
        let said = agent.line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !said.is_empty() {
            out.push(Line::from(Span::styled(
                format!("  {}", truncate_str(&said, width.saturating_sub(2))),
                Style::default().fg(theme.text_secondary),
            )));
        }
        let end = out.lines.len();
        out.agents.push(AgentSpan { start, end, agent: agent.clone() });
    }
    out.push(dim_line("Enter, ↑↓ and a click pick an agent · Enter opens it", theme));
}

const NO_CONVERSATION: &str = "This step runs code. It has no conversation.";

fn conversation_file_len(run: &Run, target: &DetailTarget) -> Option<u64> {
    match target {
        DetailTarget::Step(i) => {
            let step = run.steps.get(*i)?;
            let conv = step.conversation.as_ref()?;
            let path = run.session_events_path(&conv.session_id)?;
            std::fs::metadata(path).ok().map(|m| m.len())
        }
        DetailTarget::Node(id) => {
            if run.node_state(id) != NodeState::Running {
                return None;
            }
            let settings = bundle::node_settings(&run.summary.dir);
            let handle = settings
                .get(id)
                .and_then(|s| s.handle.as_deref())
                .unwrap_or("main");
            let session = run.sessions.iter().find(|s| s.handle == handle)?;
            std::fs::metadata(&session.events_path).ok().map(|m| m.len())
        }
        DetailTarget::Run => None,
    }
}

fn build_lines(
    run: &Run,
    target: &DetailTarget,
    answered: Option<&str>,
    width: usize,
    theme: &Theme,
    now_ms: i64,
    expanded: &HashSet<String>,
) -> Rows {
    if width < 10 {
        return Rows::new();
    }
    match target {
        DetailTarget::Run => build_run_lines(run, answered, width, theme, now_ms),
        DetailTarget::Step(i) => {
            if let Some(step) = run.steps.get(*i) {
                build_step_lines_at(run, *i, step, answered, width, theme, now_ms, expanded)
            } else {
                let mut rows = Rows::new();
                rows.push(dim_line("step not found", theme));
                rows
            }
        }
        DetailTarget::Node(id) => build_node_lines(run, id, answered, width, theme, now_ms, expanded),
    }
}

fn build_run_lines(
    run: &Run,
    answered: Option<&str>,
    width: usize,
    theme: &Theme,
    now_ms: i64,
) -> Rows {
    let mut out = Rows::new();
    let status = run.summary.status;
    // A waiting run whose gate is answered reads as done, like the run header.
    let shown = if status == RunStatus::Waiting && answered.is_some() {
        RunStatus::Completed
    } else {
        status
    };
    let status_color = run_status_color(shown, theme);
    let glyph = shown.glyph();
    let title = if run.summary.title.is_empty() {
        &run.summary.run_id
    } else {
        &run.summary.title
    };
    let head = truncate_str(&format!("{glyph} {title}"), width);
    out.push(Line::from( vec![
        Span::styled(
            format!("{glyph} "),
            Style::default().fg(status_color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            head.strip_prefix(&format!("{glyph} ")).unwrap_or(&head).to_string(),
            Style::default()
                .fg(theme.text_primary)
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    // Facts row
    let (done, total) = run.progress();
    let dur = fmt_duration(run.duration_ms(now_ms));
    let mut facts = Vec::new();
    if !run.summary.flow_name.is_empty() {
        facts.push(run.summary.flow_name.clone());
    }
    facts.push(format!("{done}/{total} nodes"));
    facts.push(dur);
    if !status.is_live() {
        let ref_ms = run.summary.finished_ms.unwrap_or(run.summary.updated_ms);
        let ago = now_ms.saturating_sub(ref_ms).max(0);
        facts.push(fmt_age(ago));
    }
    let stalled = bundle::is_stalled(&run.summary, now_ms);
    let facts_text = facts.join(" · ");
    let mut fact_spans = vec![Span::styled(
        truncate_str(&facts_text, width),
        Style::default().fg(theme.gray),
    )];
    if stalled {
        let used = UnicodeWidthStr::width(facts_text.as_str());
        if used + 10 <= width {
            fact_spans.push(Span::styled(" · ", Style::default().fg(theme.gray_dim)));
            fact_spans.push(Span::styled(
                "stalled",
                Style::default()
                    .fg(theme.warning)
                    .add_modifier(Modifier::BOLD),
            ));
        }
    }
    out.push(Line::from(fact_spans));

    if status == RunStatus::Waiting {
        if let Some(detail) = &run.summary.status_detail {
            if !detail.is_empty() {
                let color = if answered.is_some() { theme.gray } else { theme.warning };
                push_wrapped(&mut out, detail, width, Style::default().fg(color));
            }
        }
        append_gate_section(&mut out, run, answered, width, theme);
    }

    if matches!(status, RunStatus::Failed | RunStatus::TimedOut) {
        if let Some(err) = &run.summary.error {
            if !err.is_empty() {
                push_wrapped(
                    &mut out,
                    err,
                    width,
                    Style::default().fg(theme.text_secondary),
                );
            }
        }
    }

    // Stages section
    if !run.flow.nodes.is_empty() {
        push_section_rule(&mut out, "Stages", width, theme);
        let node_settings = bundle::node_settings(&run.summary.dir);
        let step_settings = bundle::step_settings(&run.summary.dir);
        let max_id_w = run
            .flow
            .nodes
            .iter()
            .map(|n| UnicodeWidthStr::width(n.id.as_str()))
            .max()
            .unwrap_or(4);

        for node in &run.flow.nodes {
            let state = run.node_state_answered(&node.id, answered.is_some());
            let s_glyph = state.glyph();
            let s_color = node_state_color(state, theme);
            let last_step = run.steps.iter().rev().find(|s| s.node_id == node.id);

            let agent_or_kind = last_step
                .and_then(|s| step_settings.get(&s.attempt_id))
                .map(AgentSettings::label)
                .filter(|l| !l.is_empty())
                .or_else(|| {
                    node_settings
                        .get(&node.id)
                        .map(AgentSettings::label)
                        .filter(|l| !l.is_empty())
                })
                .unwrap_or_else(|| node.kind.label().to_string());

            let dur_str = last_step
                .map(|s| fmt_duration(s.duration_ms()))
                .unwrap_or_default();

            let one_line = last_step.map(step_one_line_summary).unwrap_or_default();

            let id_w = UnicodeWidthStr::width(node.id.as_str());
            let pad = " ".repeat(max_id_w.saturating_sub(id_w) + 2);

            let mut spans = Vec::new();
            spans.push(Span::styled(
                format!("{s_glyph} "),
                Style::default().fg(s_color),
            ));
            spans.push(Span::styled(
                format!("{}{pad}", node.id),
                Style::default().fg(theme.text_primary),
            ));
            spans.push(Span::styled(
                agent_or_kind.clone(),
                Style::default().fg(theme.gray),
            ));
            if !dur_str.is_empty() {
                spans.push(Span::styled(
                    format!("  {dur_str}"),
                    Style::default().fg(theme.gray_dim),
                ));
            }
            let prefix_w: usize = spans
                .iter()
                .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
                .sum();
            if !one_line.is_empty() && prefix_w + 3 < width {
                let rem = width - prefix_w - 2;
                let cut = truncate_str(&one_line, rem);
                let res_color = if last_step.and_then(|s| s.error.as_ref()).is_some() {
                    theme.accent_error
                } else {
                    theme.text_secondary
                };
                spans.push(Span::styled("  ", Style::default()));
                spans.push(Span::styled(cut, Style::default().fg(res_color)));
            }
            out.push(truncate_line(Line::from(spans), width));
        }
    }

    // Last result
    if let Some(last_step) = run.steps.last() {
        let lines = format_value_lines(&last_step.output, width, theme);
        if !lines.is_empty() {
            push_section_rule(&mut out, "Last result", width, theme);
            out.append_rows(lines);
        }
    }

    // Input
    let input_lines = format_value_lines(&run.input, width, theme);
    if !input_lines.is_empty() {
        push_section_rule(&mut out, "Input", width, theme);
        out.append_rows(input_lines);
    }

    out
}

fn step_one_line_summary(step: &Step) -> String {
    if let Some(err) = &step.error {
        if !err.is_empty() {
            return first_non_empty_line(err);
        }
    }
    if let Some(route) = step
        .output
        .as_object()
        .and_then(|o| o.get("route"))
        .and_then(Value::as_str)
    {
        return format!("→ {route}");
    }
    if let Some(act) = &step.action {
        if let Some(code) = act.exit_code {
            return format!("exit {code}");
        }
    }
    match &step.output {
        Value::Null => String::new(),
        Value::String(s) => first_non_empty_line(s),
        other => value_inline_summary(other),
    }
}

/// What an empty list or object shows as a field value (drawn in the same colour as the keys beside it).
const EMPTY: &str = "(empty)";

fn is_empty_container(val: &Value) -> bool {
    match val {
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

pub(super) fn value_inline_summary(val: &Value) -> String {
    match val {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => first_non_empty_line(s),
        Value::Array(arr) => arr
            .iter()
            .map(value_inline_summary)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| {
                let vs = if is_empty_container(v) {
                    EMPTY.to_string()
                } else {
                    value_inline_summary(v)
                };
                if vs.is_empty() {
                    k.clone()
                } else {
                    format!("{k} {vs}")
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// The key/value rows as plain text, for views that hold text rather than styled lines (the step inspector).
/// Same layout as the rows: one `key  value` line per field, nested values indented, lists as `- `, `(empty)` for
/// empty lists and objects, no braces or quotes. Lines are never wrapped here; the viewer wraps.
pub(super) fn value_plain_text(val: &Value) -> String {
    if is_empty_container(val) {
        return EMPTY.to_string();
    }
    let theme = Theme::current();
    format_value_lines(val, usize::MAX / 4, &theme)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_value_lines(val: &Value, width: usize, theme: &Theme) -> Rows {
    let mut out = Rows::new();
    if matches!(val, Value::Null) {
        return out;
    }
    if let Value::String(s) = val {
        if s.trim().is_empty() {
            return out;
        }
    }
    append_value_lines(&mut out, val, 0, width, theme);
    out
}

fn append_value_lines(
    out: &mut Rows,
    val: &Value,
    indent: usize,
    width: usize,
    theme: &Theme,
) {
    let val_style = Style::default().fg(theme.text_primary);
    let key_style = Style::default().fg(theme.gray);
    let pad_indent = " ".repeat(indent);
    let body_w = width.saturating_sub(indent).max(1);

    match val {
        Value::Null => {
            if indent > 0 {
                out.push(Line::from(vec![
                    Span::raw(pad_indent),
                    Span::styled("null", val_style),
                ]));
            }
        }
        Value::Bool(b) => {
            out.push(Line::from(vec![
                Span::raw(pad_indent),
                Span::styled(b.to_string(), val_style),
            ]));
        }
        Value::Number(n) => {
            out.push(Line::from(vec![
                Span::raw(pad_indent),
                Span::styled(n.to_string(), val_style),
            ]));
        }
        Value::String(s) => {
            for src_line in source_lines(s) {
                let rows: Vec<Line<'static>> = wrap(src_line, body_w)
                    .into_iter()
                    .map(|line| {
                        if indent == 0 {
                            Line::from(Span::styled(line, val_style))
                        } else {
                            Line::from(vec![
                                Span::raw(pad_indent.clone()),
                                Span::styled(line, val_style),
                            ])
                        }
                    })
                    .collect();
                out.push_unit(rows, src_line.to_string());
            }
        }
        Value::Array(arr) => {
            for item in arr {
                let bullet_prefix = format!("{pad_indent}- ");
                let item_w = width.saturating_sub(indent + 2).max(1);
                match item {
                    Value::Object(_) | Value::Array(_) => {
                        let mut sub = Rows::new();
                        append_value_lines(&mut sub, item, 0, item_w, theme);
                        if sub.is_empty() {
                            sub.push(Line::from(Span::styled(
                                EMPTY,
                                Style::default().fg(theme.gray),
                            )));
                        }
                        let offset = out.len();
                        let Rows { lines, units, .. } = sub;
                        for (idx, sub_line) in lines.into_iter().enumerate() {
                            let mut spans = vec![Span::styled(
                                if idx == 0 {
                                    bullet_prefix.clone()
                                } else {
                                    format!("{pad_indent}  ")
                                },
                                key_style,
                            )];
                            spans.extend(sub_line.spans);
                            out.push(Line::from(spans));
                        }
                        for mut unit in units {
                            unit.start += offset;
                            unit.end += offset;
                            out.units.push(unit);
                        }
                    }
                    _ => {
                        let s = match item {
                            Value::Null => "null".to_string(),
                            Value::Bool(b) => b.to_string(),
                            Value::Number(n) => n.to_string(),
                            Value::String(s) => s.clone(),
                            _ => String::new(),
                        };
                        let wrapped = wrap(&s, item_w);
                        for (idx, line) in wrapped.into_iter().enumerate() {
                            let pfx = if idx == 0 {
                                bullet_prefix.clone()
                            } else {
                                format!("{pad_indent}  ")
                            };
                            out.push(Line::from(vec![
                                Span::styled(pfx, key_style),
                                Span::styled(line, val_style),
                            ]));
                        }
                    }
                }
            }
        }
        Value::Object(map) => {
            let max_key_w = map
                .keys()
                .map(|k| UnicodeWidthStr::width(k.as_str()))
                .max()
                .unwrap_or(0);
            for (k, v) in map {
                let kw = UnicodeWidthStr::width(k.as_str());
                let key_pad = " ".repeat(max_key_w.saturating_sub(kw) + 2);
                match v {
                    _ if is_empty_container(v) => {
                        out.push(Line::from(vec![
                            Span::raw(pad_indent.clone()),
                            Span::styled(format!("{k}{key_pad}"), key_style),
                            Span::styled(EMPTY, Style::default().fg(theme.gray)),
                        ]));
                    }
                    Value::Object(_) | Value::Array(_) => {
                        out.push(Line::from(vec![
                            Span::raw(pad_indent.clone()),
                            Span::styled(k.clone(), key_style),
                        ]));
                        append_value_lines(out, v, indent + 2, width, theme);
                    }
                    _ => {
                        let s = match v {
                            Value::Null => "null".to_string(),
                            Value::Bool(b) => b.to_string(),
                            Value::Number(n) => n.to_string(),
                            Value::String(s) => s.clone(),
                            _ => String::new(),
                        };
                        let prefix_w = indent + max_key_w + 2;
                        let val_w = width.saturating_sub(prefix_w).max(1);
                        let wrapped = wrap(&s, val_w);
                        for (idx, line) in wrapped.into_iter().enumerate() {
                            if idx == 0 {
                                out.push(Line::from(vec![
                                    Span::raw(pad_indent.clone()),
                                    Span::styled(format!("{k}{key_pad}"), key_style),
                                    Span::styled(line, val_style),
                                ]));
                            } else {
                                out.push(Line::from(vec![
                                    Span::raw(" ".repeat(prefix_w)),
                                    Span::styled(line, val_style),
                                ]));
                            }
                        }
                    }
                }
            }
        }
    }
}

fn first_non_empty_line(s: &str) -> String {
    s.lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn build_step_lines(
    run: &Run,
    step_idx: usize,
    step: &Step,
    answered: Option<&str>,
    width: usize,
    theme: &Theme,
) -> Rows {
    build_step_lines_at(
        run,
        step_idx,
        step,
        answered,
        width,
        theme,
        run.summary.updated_ms,
        &HashSet::new(),
    )
}

fn build_step_lines_at(
    run: &Run,
    step_idx: usize,
    step: &Step,
    answered: Option<&str>,
    width: usize,
    theme: &Theme,
    now_ms: i64,
    expanded: &HashSet<String>,
) -> Rows {
    let mut out = Rows::new();

    let is_last_of_node = run
        .steps
        .iter()
        .rposition(|s| s.node_id == step.node_id)
        == Some(step_idx);
    let is_gate = run.summary.status == RunStatus::Waiting
        && run.summary.waiting_on.as_deref() == Some(step.node_id.as_str())
        && is_last_of_node;

    let outcome = effective_outcome(step);
    let (glyph, glyph_color) = if is_gate && answered.is_none() {
        (NodeState::Waiting.glyph(), theme.warning)
    } else if is_gate {
        // The gate has been answered: done, like the graph and the run header.
        let state = NodeState::Done(Outcome::Ok);
        (state.glyph(), node_state_color(state, theme))
    } else {
        let state = NodeState::Done(outcome);
        (state.glyph(), node_state_color(state, theme))
    };

    let time_budget = step_time_budget(run, step, now_ms);
    let timing = time_budget.badge_label();
    out.push(title_row_right(
        glyph,
        glyph_color,
        &step.node_id,
        &timing,
        width,
        theme,
    ));

    // Facts row
    let settings_map = bundle::step_settings(&run.summary.dir);
    let agent_lbl = settings_map
        .get(&step.attempt_id)
        .map(AgentSettings::label)
        .filter(|s| !s.is_empty())
        .or_else(|| step.agent_name.clone());

    let attempt_budget = step_attempt_budget(run, step);
    let recorded_exit_code = step
        .action
        .as_ref()
        .and_then(|act| act.exit_code)
        .or_else(|| step.output.get("exitCode").and_then(Value::as_i64));

    let mut facts = Vec::new();
    if let Some(lbl) = agent_lbl {
        if !lbl.is_empty() {
            facts.push(lbl);
        }
    }
    facts.push(step.kind.label().to_string());
    if let Some(act) = &step.action {
        if !act.action_type.is_empty() && act.action_type != step.kind.label() {
            facts.push(act.action_type.clone());
        }
    }
    facts.push(format!("attempt {}", attempt_budget.attempt));
    facts.extend(step_tool_calls(run, step));
    if let Some(code) = recorded_exit_code {
        facts.push(format!("exit {code}"));
    }
    let facts_str = truncate_str(&facts.join(" · "), width);
    out.push(Line::from(Span::styled(
        facts_str,
        Style::default().fg(theme.gray),
    )));

    // Keep the failure prominent through its heading and position, without
    // colouring every line of past output as an active warning.
    let failure_tail = failure_tail_for_step(run, step);
    if let Some(diagnostic) = failure_tail.as_deref().or(step.error.as_deref()).filter(|s| !s.is_empty()) {
        push_section_rule(&mut out, "Failure", width, theme);
        push_wrapped(
            &mut out,
            diagnostic,
            width,
            Style::default().fg(theme.text_secondary),
        );
    }

    if is_gate {
        if let Some(detail) = &run.summary.status_detail {
            if !detail.is_empty() {
                let color = if answered.is_some() {
                    theme.gray
                } else {
                    theme.warning
                };
                push_wrapped(&mut out, detail, width, Style::default().fg(color));
            }
        }
        append_gate_section(&mut out, run, answered, width, theme);
    }

    // Compact attempt digest (verdict, validation, file scope, short note, affordances)
    let verdict = extract_step_verdict(run, step_idx);
    let (validation, file_digest) = if step.kind == NodeKind::Acp {
        (
            extract_step_validations(run, step, &[]),
            digest_step_files(run, step, &[]),
        )
    } else {
        (Default::default(), Default::default())
    };
    let validation_badge = validation.badge_label();
    let file_summary = file_digest.summary_line();
    let note = if step.kind == NodeKind::Acp && !is_gate {
        extract_step_note(step, verdict.as_ref())
    } else {
        None
    };

    let has_brief_digest = verdict.is_some()
        || validation_badge.is_some()
        || !file_summary.is_empty()
        || note.is_some();

    if has_brief_digest {
        push_section_rule(&mut out, "Digest", width, theme);
        if let Some(v) = &verdict {
            push_wrapped(
                &mut out,
                &v.summary_line(),
                width,
                Style::default().fg(theme.text_primary),
            );
        }
        if let Some(badge) = &validation_badge {
            let color = if validation.resolved {
                theme.gray
            } else {
                theme.warning
            };
            push_wrapped(&mut out, badge, width, Style::default().fg(color));
        }
        if !file_summary.is_empty() {
            let color = if file_digest.out_of_scope_files.is_empty() {
                theme.text_secondary
            } else {
                theme.warning
            };
            push_wrapped(&mut out, &file_summary, width, Style::default().fg(color));
        }
        if let Some((note_text, _)) = &note {
            push_wrapped(
                &mut out,
                note_text,
                width,
                Style::default().fg(theme.text_secondary),
            );
        }
    }

    let agents = step_agents::of_attempt(&step_agents::load(run), &step.attempt_id);
    push_agents(&mut out, &agents, width, theme, now_ms);
    if agents.is_empty() && step.conversation.is_none() && step_agents::runs_code(step.kind) {
        push_wrapped(&mut out, NO_CONVERSATION, width, Style::default().fg(theme.gray_dim));
    }

    let affordance = if !agents.is_empty() {
        "Enter on this line opens the step"
    } else if step.conversation.is_some() {
        "Enter inspect · r replay"
    } else {
        "Enter inspect"
    };
    push_wrapped(&mut out, affordance, width, Style::default().fg(theme.gray_dim));

    // Command (for actions, after any failure tail)
    if let Some(action) = &step.action {
        let mut cmd_parts = Vec::new();
        if let Some(cmd) = &action.command {
            if !cmd.is_empty() {
                cmd_parts.push(cmd.clone());
            }
        }
        for arg in &action.args {
            cmd_parts.push(arg.clone());
        }
        let has_cmd = !cmd_parts.is_empty();
        let has_cwd = action.cwd.as_deref().is_some_and(|c| !c.is_empty());
        if has_cmd || has_cwd {
            push_section_rule(&mut out, "Command", width, theme);
            if has_cmd {
                let cmd_line = cmd_parts.join(" ");
                push_wrapped(
                    &mut out,
                    &cmd_line,
                    width,
                    Style::default().fg(theme.command),
                );
            }
            if let Some(cwd) = &action.cwd {
                if !cwd.is_empty() {
                    push_wrapped(&mut out, cwd, width, Style::default().fg(theme.path));
                }
            }
        }
    }

    // When a finished agent step already has brief digest evidence, keep its
    // first view free of raw prompt dumps, redundant wrapper fields, and
    // repeated transcript; full evidence stays reachable via Enter / r.
    let suppress_agent_dumps = step.kind == NodeKind::Acp && has_brief_digest;

    // Prompt
    if !suppress_agent_dumps {
        if let Some(prompt) = &step.prompt_text {
            if !prompt.trim().is_empty() {
                let mut body = Rows::new();
                push_wrapped_capped(
                    &mut body,
                    prompt,
                    width,
                    14,
                    Style::default().fg(theme.text_secondary),
                    theme,
                );
                push_foldable(&mut out, "Prompt", "Prompt", body, width, theme, expanded);
            }
        }
    }

    // Conversation
    if !suppress_agent_dumps {
        // With agents listed above, a session file that is gone leaves nothing to add.
        let shown = step.conversation.as_ref().filter(|conv| {
            agents.is_empty() || run.session_events_path(&conv.session_id).is_some_and(|path| path.is_file())
        });
        if let Some(conv) = shown {
            push_section_rule(&mut out, "Conversation", width, theme);
            match run.session_events_path(&conv.session_id) {
                Some(path) => {
                    append_conversation(
                        &mut out,
                        path,
                        Some((conv.event_start_seq, conv.event_end_seq)),
                        None,
                        width,
                        theme,
                        expanded,
                    );
                }
                None => {
                    out.push(dim_line("session events file not found", theme));
                }
            }
        }
    }

    // Result
    let show_result = !suppress_agent_dumps
        || has_extra_result_fields(run, step, note.as_ref().is_some_and(|(_, full)| *full));
    if show_result {
        let result_lines = format_value_lines(&step.output, width, theme);
        if !result_lines.is_empty() {
            push_section_rule(&mut out, "Result", width, theme);
            out.append_rows(result_lines);
        }
    }

    // stdout / stderr for actions
    if let Some(art) = &step.stdout {
        if art.bytes > 0 {
            append_artifact_section(&mut out, "stdout", &run.summary.dir, art, width, theme, expanded);
        }
    }
    if let Some(art) = &step.stderr {
        if art.bytes > 0 {
            append_artifact_section(&mut out, "stderr", &run.summary.dir, art, width, theme, expanded);
        }
    }

    // Events
    let evs: Vec<_> = run
        .step_events(&step.attempt_id)
        .into_iter()
        .filter(|e| e.kind != "node_heartbeat")
        .collect();
    if !evs.is_empty() {
        let label = format!("Events ({})", evs.len());
        let base_ms = if step.started_ms > 0 {
            step.started_ms
        } else {
            evs.first().map(|e| e.at_ms).unwrap_or(0)
        };
        let mut body = Rows::new();
        for ev in evs {
            body.push(format_trace_event(ev, base_ms, width, theme));
        }
        push_foldable(&mut out, "Events", &label, body, width, theme, expanded);
    }

    out
}

fn failure_tail_for_step(run: &Run, step: &Step) -> Option<String> {
    if effective_outcome(step) == Outcome::Ok {
        return None;
    }

    const TAIL_ARTIFACT_MAX_BYTES: usize = 64 * 1024;

    let error = step
        .error
        .as_deref()
        .or_else(|| step.output.get("error").and_then(Value::as_str))
        .filter(|s| !s.trim().is_empty());

    let inline_stderr = step
        .output
        .get("stderr")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty());

    let artifact_stderr = if error.is_none() && inline_stderr.is_none() {
        step.stderr
            .as_ref()
            .filter(|a| a.bytes > 0)
            .and_then(|art| {
                bundle::read_artifact(&run.summary.dir, art, TAIL_ARTIFACT_MAX_BYTES).ok()
            })
            .filter(|s| !s.trim().is_empty())
    } else {
        None
    };

    let output_tail = step
        .output
        .get("outputTail")
        .or_else(|| step.output.get("output_tail"))
        .or_else(|| step.output.get("tail"))
        .or_else(|| step.output.get("message"))
        .and_then(Value::as_str)
        .or(step.raw_text.as_deref())
        .filter(|s| !s.trim().is_empty());

    let inline_stdout = step
        .output
        .get("stdout")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty());

    let artifact_stdout = if error.is_none()
        && inline_stderr.is_none()
        && artifact_stderr.is_none()
        && output_tail.is_none()
        && inline_stdout.is_none()
    {
        step.stdout
            .as_ref()
            .filter(|a| a.bytes > 0)
            .and_then(|art| {
                bundle::read_artifact(&run.summary.dir, art, TAIL_ARTIFACT_MAX_BYTES).ok()
            })
            .filter(|s| !s.trim().is_empty())
    } else {
        None
    };

    if let Some(trimmed) = step_digest::trim_failure_tail(
        error,
        inline_stderr.or(artifact_stderr.as_deref()),
        output_tail,
        inline_stdout.or(artifact_stdout.as_deref()),
        non_zero_exit_code(step),
        step_digest::DEFAULT_FAILURE_MAX_LINES,
        step_digest::DEFAULT_FAILURE_MAX_CHARS,
    ) {
        return Some(trimmed);
    }

    step_failure_reason(step)
}

fn extract_step_note(step: &Step, verdict: Option<&StepVerdict>) -> Option<(String, bool)> {
    const NOTE_KEYS: &[&str] = &[
        "summary",
        "note",
        "notes",
        "message",
        "answer",
        "reason",
        "rationale",
        "explanation",
        "detail",
    ];

    let raw = match &step.output {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.starts_with('{') || trimmed.starts_with('[') {
                return None;
            }
            trimmed
        }
        Value::Object(map) => NOTE_KEYS.iter().find_map(|key| {
            map.get(*key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })?,
        _ => return None,
    };

    if let Some(v) = verdict {
        if let Some(reason) = v.reason.as_deref() {
            let reason_prefix = reason.trim_end_matches('…');
            if !reason_prefix.is_empty()
                && (raw == reason || raw.starts_with(reason_prefix) || reason.starts_with(raw))
            {
                return None;
            }
        }
    }

    Some(truncate_note_text(raw))
}

fn truncate_note_text(text: &str) -> (String, bool) {
    const MAX_LINES: usize = 3;
    const MAX_CHARS: usize = 240;

    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return (String::new(), true);
    }

    let mut truncated = lines.len() > MAX_LINES;
    let joined = lines
        .iter()
        .take(MAX_LINES)
        .copied()
        .collect::<Vec<_>>()
        .join("\n");

    let char_count = joined.chars().count();
    let mut out = if char_count > MAX_CHARS {
        truncated = true;
        joined.chars().take(MAX_CHARS.saturating_sub(1)).collect()
    } else {
        joined
    };

    if truncated {
        out = out.trim_end().to_string();
        out.push('…');
    }

    (out, !truncated)
}

fn has_extra_result_fields(run: &Run, step: &Step, note_covered_entire_string: bool) -> bool {
    match &step.output {
        Value::Null => false,
        Value::String(s) => !s.trim().is_empty() && !note_covered_entire_string,
        Value::Array(arr) => !arr.is_empty(),
        Value::Bool(_) | Value::Number(_) => true,
        Value::Object(map) => {
            if map.is_empty() {
                return false;
            }
            let switch_on_key = run.flow.edges.iter().find_map(|edge| match edge {
                FlowEdge::Switch { from, on, .. } if from == &step.node_id => on.split('.').next(),
                _ => None,
            });
            map.keys()
                .any(|key| !is_digest_covered_key(key, switch_on_key))
        }
    }
}

fn is_digest_covered_key(key: &str, switch_on_key: Option<&str>) -> bool {
    if switch_on_key == Some(key) {
        return true;
    }
    matches!(
        key,
        "verdict"
            | "decision"
            | "route"
            | "reason"
            | "rationale"
            | "summary"
            | "explanation"
            | "detail"
            | "notes"
            | "note"
            | "message"
            | "answer"
            | "ok"
            | "status"
    )
}

fn append_artifact_section(
    out: &mut Rows,
    title: &str,
    run_dir: &Path,
    artifact: &bundle::ArtifactRef,
    width: usize,
    theme: &Theme,
    expanded: &HashSet<String>,
) {
    const MAX_BYTES: usize = 64 * 1024;
    let mut body = Rows::new();
    match bundle::read_artifact(run_dir, artifact, MAX_BYTES) {
        Ok(text) => {
            if text.is_empty() {
                return;
            }
            let raw_lines: Vec<&str> = text.lines().collect();
            let start = raw_lines.len().saturating_sub(30);
            for raw in &raw_lines[start..] {
                push_wrapped(&mut body, raw, width, Style::default().fg(theme.text_primary));
            }
            if artifact.bytes > MAX_BYTES as u64 {
                body.push(dim_line("… output cut at 64 KiB", theme));
            }
        }
        Err(_) => {
            body.push(dim_line("artifact unreadable", theme));
        }
    }
    push_foldable(out, title, title, body, width, theme, expanded);
}

fn build_node_lines(
    run: &Run,
    node_id: &str,
    answered: Option<&str>,
    width: usize,
    theme: &Theme,
    now_ms: i64,
    expanded: &HashSet<String>,
) -> Rows {
    let mut out = Rows::new();
    let state = run.node_state(node_id);
    let shown = run.node_state_answered(node_id, answered.is_some());
    let glyph = shown.glyph();
    let color = node_state_color(shown, theme);

    out.push(title_row_right(glyph, color, node_id, "", width, theme));

    let settings = bundle::node_settings(&run.summary.dir);
    let agent_lbl = settings
        .get(node_id)
        .map(AgentSettings::label)
        .filter(|s| !s.is_empty());
    let flow_node = run.flow.nodes.iter().find(|n| n.id == node_id);
    let mut facts = Vec::new();
    if let Some(lbl) = agent_lbl {
        facts.push(lbl);
    }
    if let Some(n) = flow_node {
        facts.push(n.kind.label().to_string());
    }
    let handle = settings
        .get(node_id)
        .and_then(|s| s.handle.as_deref())
        .unwrap_or("main");
    let live_session = (state == NodeState::Running)
        .then(|| run.sessions.iter().find(|s| s.handle == handle))
        .flatten();
    let min_exclusive = live_session.and_then(|sess| last_recorded_seq(run, &sess.id));
    facts.extend(live_tool_calls(run, node_id, handle));
    if !facts.is_empty() {
        out.push(Line::from(Span::styled(
            truncate_str(&facts.join(" · "), width),
            Style::default().fg(theme.gray),
        )));
    }

    match state {
        NodeState::Running => {
            let agents = target_agents(run, &DetailTarget::Node(node_id.to_string()));
            let has_agents = !agents.is_empty();
            push_agents(&mut out, &agents, width, theme, now_ms);
            let runs_code = flow_node.is_some_and(|n| step_agents::runs_code(n.kind));
            if runs_code && !has_agents {
                out.push(Line::default());
                push_wrapped(&mut out, NO_CONVERSATION, width, Style::default().fg(theme.gray_dim));
            }
            // An agent step's own text; a step that runs code has none.
            let written = live_session.is_some_and(|sess| sess.events_path.is_file());
            if !runs_code && (written || !has_agents) {
                push_section_rule(&mut out, "Conversation (live)", width, theme);
            }
            if runs_code || (has_agents && !written) {
                // Nothing of its own to show.
            } else if live_session.is_some() && !written {
                out.push(dim_line("the agent has not written anything yet", theme));
            } else if let Some(sess) = live_session {
                append_conversation(
                    &mut out,
                    &sess.events_path,
                    None,
                    min_exclusive,
                    width,
                    theme,
                    expanded,
                );
            } else {
                out.push(dim_line("no session bound yet", theme));
            }

            let finished_attempts: std::collections::HashSet<&str> =
                run.steps.iter().map(|s| s.attempt_id.as_str()).collect();
            let evs: Vec<_> = run
                .events
                .iter()
                .filter(|e| {
                    e.node_id.as_deref() == Some(node_id)
                        && e.attempt_id
                            .as_deref()
                            .map(|a| !finished_attempts.contains(a))
                            .unwrap_or(true)
                        && e.kind != "node_heartbeat"
                })
                .collect();
            if !evs.is_empty() {
                let label = format!("Events ({})", evs.len());
                let base_ms = evs.first().map(|e| e.at_ms).unwrap_or(run.summary.started_ms);
                let mut body = Rows::new();
                for ev in evs {
                    body.push(format_trace_event(ev, base_ms, width, theme));
                }
                push_foldable(&mut out, "Events", &label, body, width, theme, expanded);
            }
        }
        NodeState::Waiting => {
            if let Some(detail) = &run.summary.status_detail {
                if !detail.is_empty() {
                    let color = if answered.is_some() { theme.gray } else { theme.warning };
                    push_wrapped(&mut out, detail, width, Style::default().fg(color));
                }
            }
            append_gate_section(&mut out, run, answered, width, theme);
        }
        NodeState::NotRun => {
            let msg = if matches!(
                run.summary.status,
                RunStatus::Running | RunStatus::Waiting
            ) {
                "not run yet"
            } else {
                "not run"
            };
            out.push(dim_line(msg, theme));
        }
        NodeState::Done(_) => {
            out.push(dim_line("completed", theme));
        }
    }

    out
}

fn append_gate_section(
    out: &mut Rows,
    run: &Run,
    answered: Option<&str>,
    width: usize,
    theme: &Theme,
) {
    let choices = bundle::gate_choices(run);
    if choices.is_empty() && answered.is_some() {
        return;
    }
    push_section_rule(out, "Gate", width, theme);
    if choices.is_empty() {
        out.push(dim_line(
            "no next step declared: re-run the flow to continue",
            theme,
        ));
        return;
    }
    for (idx, (label, flow_file)) in choices.iter().enumerate() {
        let spans = match answered {
            // Answered: nothing to pick any more, so no key numbers; the picked one is ticked.
            Some(picked) => {
                let chosen = picked.eq_ignore_ascii_case(label);
                let (mark, mark_color, label_style) = if chosen {
                    (
                        "✓ ",
                        theme.accent_success,
                        Style::default()
                            .fg(theme.text_primary)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    ("  ", theme.gray_dim, Style::default().fg(theme.gray))
                };
                vec![
                    Span::styled(mark, Style::default().fg(mark_color)),
                    Span::styled(format!("{label} "), label_style),
                    Span::styled("→ ", Style::default().fg(theme.gray_dim)),
                    Span::styled(flow_file.clone(), Style::default().fg(theme.gray)),
                ]
            }
            None => {
                let n = idx + 1;
                vec![
                    Span::styled(
                        format!("[{n}] "),
                        Style::default()
                            .fg(theme.warning)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("{label} "),
                        Style::default()
                            .fg(theme.text_primary)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled("→ ", Style::default().fg(theme.gray_dim)),
                    Span::styled(flow_file.clone(), Style::default().fg(theme.path)),
                ]
            }
        };
        out.push(truncate_line(Line::from(spans), width));
    }
}

#[derive(Debug, Clone)]
enum ConvItem {
    Prompt(String),
    Thought(String),
    ToolCall(ConvTool),
    Message(String),
    /// A message the operator sent the running step (`m` on the Run screen): a `user_message_chunk`.
    Operator(String),
}

/// Title acpx stamps on every `tool_call_update` the agent sent without one (acpx `runtime.js`); it is never a real name.
const ACPX_PLACEHOLDER_TITLE: &str = "tool call";

/// One tool call folded from its `tool_call` create and every `tool_call_update` for the same id.
#[derive(Debug, Clone, Default)]
struct ConvTool {
    id: String,
    /// The tool's real name from the create record ("Terminal", "Read File", "grep"); empty when only the placeholder arrived.
    name: String,
    /// ACP `kind` from the create record ("execute", "read", "search", "edit").
    kind: String,
    /// Every non-placeholder title seen after the create, latest last (Claude puts the command or "Read <path>" here).
    detail_title: String,
    /// `rawInput` keys merged across records; later records carry supersets.
    input: serde_json::Map<String, Value>,
    status: String,
    /// The tool's output (`rawOutput` string, list, or ACP `content` text), kept for the expand view.
    output: Option<String>,
}

impl ConvTool {
    fn is_placeholder(title: &str) -> bool {
        let t = title.trim();
        t.is_empty() || t == ACPX_PLACEHOLDER_TITLE
    }

    fn input_str(&self, key: &str) -> Option<&str> {
        self.input
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    fn absorb(&mut self, update: &Value) {
        if let Some(t) = update.get("title").and_then(Value::as_str) {
            if !Self::is_placeholder(t) {
                if self.name.is_empty() {
                    self.name = t.trim().to_string();
                } else if t.trim() != self.name {
                    self.detail_title = t.trim().to_string();
                }
            }
        }
        if let Some(k) = update.get("kind").and_then(Value::as_str) {
            if !k.is_empty() {
                self.kind = k.to_string();
            }
        }
        if let Some(Value::Object(map)) = update.get("rawInput") {
            for (k, v) in map {
                self.input.insert(k.clone(), v.clone());
            }
        }
        if let Some(s) = update.get("status").and_then(Value::as_str) {
            if !s.is_empty() {
                self.status = s.to_string();
            }
        }
        if let Some(out) = tool_output_text(update) {
            self.output = Some(out);
        }
    }

    fn is_execute(&self) -> bool {
        self.kind == "execute"
            || matches!(self.name.as_str(), "Terminal" | "Bash")
            || self.input_str("command").is_some()
    }

    /// The bold label, the way grok's scrollback heads its tool rows ("Run", "Read", "Search", "Edit").
    fn label(&self) -> String {
        if self.is_execute() {
            return "Run".to_string();
        }
        match (self.kind.as_str(), self.name.as_str()) {
            ("read", _) | (_, "Read File" | "Read") => "Read".to_string(),
            ("search", _) | (_, "grep" | "Grep" | "Glob" | "glob") => "Search".to_string(),
            ("edit", _) | (_, "Edit" | "MultiEdit") => "Edit".to_string(),
            (_, "Write") => "Write".to_string(),
            (_, name) if name.starts_with("mcp__") => {
                name.rsplit("__").next().unwrap_or(name).to_string()
            }
            (_, "") => "tool".to_string(),
            (_, name) => name.to_string(),
        }
    }

    /// The command, path or pattern that follows the label on the row.
    fn detail(&self) -> String {
        if self.is_execute() {
            if let Some(cmd) = self.input_str("command") {
                return flatten(cmd);
            }
            // No rawInput arrived; Claude's first update title is the command itself.
            return flatten(&self.detail_title);
        }
        let label = self.label();
        if matches!(label.as_str(), "Read" | "Edit" | "Write") {
            // Claude's title is "Read <relative path> (from line N)"; prefer it over the absolute rawInput path.
            if let Some(rest) = self.detail_title.strip_prefix(&format!("{label} ")) {
                if !rest.trim().is_empty() {
                    return flatten(rest);
                }
            }
            if let Some(p) = self.input_str("file_path").or_else(|| self.input_str("path")) {
                return flatten(p);
            }
        }
        if label == "Search" {
            if let Some(pat) = self.input_str("pattern") {
                return match self.input_str("path") {
                    Some(p) => format!("\"{}\" in {}", flatten(pat), flatten(p)),
                    None => format!("\"{}\"", flatten(pat)),
                };
            }
        }
        for key in ["file_path", "path", "query", "url", "action", "description", "prompt"] {
            if let Some(v) = self.input_str(key) {
                return flatten(v);
            }
        }
        if !self.detail_title.is_empty() {
            return flatten(&self.detail_title);
        }
        if self.status == "failed" {
            if let Some(out) = &self.output {
                return first_non_empty_line(out);
            }
        }
        String::new()
    }
}

/// Newlines collapse to spaces so the row stays one line.
fn flatten(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Output text from a tool record: `rawOutput` as acpx forwards it (bare string, list, object) or an ACP `content` array.
fn tool_output_text(update: &Value) -> Option<String> {
    fn value_text(v: &Value) -> Option<String> {
        match v {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            Value::Array(items) => {
                let parts: Vec<String> = items
                    .iter()
                    .filter_map(|it| {
                        it.get("text")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or_else(|| {
                                it.get("content")
                                    .and_then(|c| c.get("text"))
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                            })
                            .or_else(|| Some(it.to_string()))
                    })
                    .collect();
                (!parts.is_empty()).then(|| parts.join("\n"))
            }
            other => Some(other.to_string()),
        }
    }
    update
        .get("rawOutput")
        .and_then(value_text)
        .or_else(|| update.get("content").and_then(value_text))
        .filter(|s| !s.is_empty())
}

/// The last event of session `session_id` that a finished step already claims.
pub(super) fn last_recorded_seq(run: &Run, session_id: &str) -> Option<u64> {
    run.steps
        .iter()
        .filter_map(|s| s.conversation.as_ref())
        .filter(|c| c.session_id == session_id)
        .map(|c| c.event_end_seq)
        .max()
}

/// `62 of 200 calls` for a finished agent step.
pub(super) fn step_tool_calls(run: &Run, step: &Step) -> Option<String> {
    let conv = step.conversation.as_ref()?;
    let path = run.session_events_path(&conv.session_id)?;
    tool_call_fact(
        count_tool_calls(path, Some((conv.event_start_seq, conv.event_end_seq)), None),
        bundle::tool_call_limit(&run.summary.dir, &step.node_id),
    )
}

/// `62 of 200 calls` so far for the agent step running now, whose session is `handle`.
pub(super) fn live_tool_calls(run: &Run, node_id: &str, handle: &str) -> Option<String> {
    let agent = run.flow.nodes.iter().any(|n| n.id == node_id && n.kind == NodeKind::Acp);
    if !agent || run.node_state(node_id) != NodeState::Running {
        return None;
    }
    let sess = run.sessions.iter().find(|s| s.handle == handle)?;
    tool_call_fact(
        count_tool_calls(&sess.events_path, None, last_recorded_seq(run, &sess.id)),
        bundle::tool_call_limit(&run.summary.dir, node_id),
    )
}

/// Tool calls started in a session's events file, over the same range as [`append_conversation`].
fn count_tool_calls(
    path: &Path,
    seq_range: Option<(u64, u64)>,
    min_exclusive_seq: Option<u64>,
) -> usize {
    let Ok(raw) = std::fs::read(path) else {
        return 0;
    };
    let raw = String::from_utf8_lossy(&raw);
    // Only these lines can start a call, so the long output lines are never parsed.
    let calls: Vec<&str> = raw.lines().filter(|l| l.contains("\"tool_call\"")).collect();
    parse_conversation_items(&calls.join("\n"), seq_range, min_exclusive_seq)
        .iter()
        .filter(|item| matches!(item, ConvItem::ToolCall(_)))
        .count()
}

/// `62 of 200 calls`, or `62 calls` when the step has no limit; None when there is nothing to say.
fn tool_call_fact(calls: usize, limit: Option<u64>) -> Option<String> {
    match (calls, limit) {
        (n, Some(limit)) => Some(format!("{n} of {limit} calls")),
        (0, None) => None,
        (1, None) => Some("1 call".to_string()),
        (n, None) => Some(format!("{n} calls")),
    }
}

fn append_conversation(
    out: &mut Rows,
    path: &Path,
    seq_range: Option<(u64, u64)>,
    min_exclusive_seq: Option<u64>,
    width: usize,
    theme: &Theme,
    expanded: &HashSet<String>,
) {
    let raw = match std::fs::read(path) {
        Ok(s) => s,
        Err(_) => {
            out.push(dim_line("session events file unavailable", theme));
            return;
        }
    };

    let raw = String::from_utf8_lossy(&raw);
    let items = parse_conversation_items(&raw, seq_range, min_exclusive_seq);
    if items.is_empty() {
        out.push(dim_line("no conversation events", theme));
        return;
    }

    let mut prev_kind: Option<u8> = None;
    for item in items {
        let kind_tag = match &item {
            ConvItem::Prompt(_) => 1,
            ConvItem::Thought(_) => 2,
            ConvItem::ToolCall { .. } => 3,
            ConvItem::Message(_) => 4,
            ConvItem::Operator(_) => 5,
        };
        if let Some(prev) = prev_kind {
            if prev != kind_tag {
                out.push(Line::default());
            }
        }
        prev_kind = Some(kind_tag);

        match item {
            ConvItem::Prompt(text) => {
                let wrapped = wrap(&text, width);
                let style = Style::default().fg(theme.gray_dim);
                for line in wrapped.into_iter().take(3) {
                    out.push(Line::from(Span::styled(line, style)));
                }
            }
            ConvItem::Thought(text) => {
                let body_w = width.saturating_sub(2).max(1);
                let wrapped = wrap(&text, body_w);
                let thought_style = Style::default()
                    .fg(theme.gray)
                    .add_modifier(Modifier::ITALIC);
                for (idx, line) in wrapped.into_iter().enumerate() {
                    let prefix = if idx == 0 { "∴ " } else { "  " };
                    out.push(Line::from(vec![
                        Span::styled(prefix, Style::default().fg(theme.gray_dim)),
                        Span::styled(line, thought_style),
                    ]));
                }
            }
            ConvItem::ToolCall(tool) => {
                let start = out.len();
                let open = expanded.contains(&tool.id);
                out.push_unit(
                    vec![tool_row_line(&tool, open, width, theme)],
                    tool_copy_text(&tool),
                );
                if open {
                    append_tool_body(out, &tool, width, theme);
                }
                out.tools.push(ToolSpan {
                    start,
                    end: out.len(),
                    id: tool.id.clone(),
                });
            }
            ConvItem::Message(text) => {
                push_wrapped(
                    out,
                    &text,
                    width,
                    Style::default().fg(theme.text_primary),
                );
            }
            // Set apart from the agent's text: a labelled first row, then the message in the accent colour.
            ConvItem::Operator(text) => {
                let body_w = width.saturating_sub(2).max(1);
                let label = Style::default().fg(theme.accent_user).add_modifier(Modifier::BOLD);
                let body = Style::default().fg(theme.accent_user);
                out.push(Line::from(Span::styled("❯ your message", label)));
                for line in wrap(&text, body_w) {
                    out.push(Line::from(vec![
                        Span::styled("│ ", Style::default().fg(theme.accent_user)),
                        Span::styled(line, body),
                    ]));
                }
            }
        }
    }
}

/// One tool row: `▸ Run  git status --short          completed`, status pinned right; `▾` when expanded.
fn tool_row_line(tool: &ConvTool, open: bool, width: usize, theme: &Theme) -> Line<'static> {
    let status = if tool.status.is_empty() {
        "running".to_string()
    } else {
        tool.status.clone()
    };
    let status_color = match status.as_str() {
        "completed" => theme.accent_success,
        "failed" => theme.accent_error,
        _ => theme.accent_running,
    };
    let label = tool.label();
    let detail = tool.detail();
    let status_w = UnicodeWidthStr::width(status.as_str());
    // "▸ " + label + "  " + detail + "  " + status
    let left_max = width.saturating_sub(status_w + 2).max(1);
    let label_cut = truncate_str(&label, left_max.saturating_sub(2));
    let label_w = UnicodeWidthStr::width(label_cut.as_str());
    let mut spans = vec![
        Span::styled(
            if open { "▾ " } else { "▸ " },
            Style::default().fg(theme.accent_tool),
        ),
        Span::styled(
            label_cut,
            Style::default()
                .fg(theme.text_primary)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    let mut used = 2 + label_w;
    let detail_room = left_max.saturating_sub(used + 2);
    if !detail.is_empty() && detail_room > 0 {
        let detail_cut = truncate_str(&detail, detail_room);
        used += 2 + UnicodeWidthStr::width(detail_cut.as_str());
        spans.push(Span::raw("  "));
        spans.push(Span::styled(
            detail_cut,
            Style::default().fg(theme.text_secondary),
        ));
    }
    let pad = width.saturating_sub(used + status_w).max(2);
    spans.push(Span::raw(" ".repeat(pad)));
    spans.push(Span::styled(status, Style::default().fg(status_color)));
    truncate_line(Line::from(spans), width)
}

/// Output rows shown under an expanded tool before the `… +N lines` tail.
const TOOL_OUTPUT_ROWS: usize = 20;
/// Command rows shown under an expanded Run before its output.
const TOOL_COMMAND_ROWS: usize = 6;

/// What `y` copies on a tool header row: the label and the full, unflattened command or path.
fn tool_copy_text(tool: &ConvTool) -> String {
    let full = if tool.is_execute() {
        tool.input_str("command").map(str::to_string)
    } else {
        None
    };
    let detail = full.unwrap_or_else(|| tool.detail());
    if detail.is_empty() {
        tool.label()
    } else {
        format!("{} {}", tool.label(), detail)
    }
}

/// The rows under an expanded tool: the full `$ command` for Run, then the output the way grok's scrollback
/// draws an Execute result (ANSI colours rendered, on the dark panel), capped with a `… +N lines` tail.
fn append_tool_body(out: &mut Rows, tool: &ConvTool, width: usize, theme: &Theme) {
    const INDENT: &str = "    ";
    let body_w = width.saturating_sub(INDENT.len()).max(10);
    let panel = theme.bg_dark;
    let pad_to = |mut line: Line<'static>| -> Line<'static> {
        line.spans.insert(0, Span::raw(INDENT));
        let used: usize = line
            .spans
            .iter()
            .map(|s| UnicodeWidthStr::width(s.content.as_ref()))
            .sum();
        if used < width {
            line.spans.push(Span::raw(" ".repeat(width - used)));
        }
        for span in line.spans.iter_mut().skip(1) {
            span.style = span.style.bg(panel);
        }
        line
    };

    if tool.is_execute() {
        if let Some(cmd) = tool.input_str("command") {
            let cmd_style = Style::default().fg(theme.text_secondary);
            let mut rows = Vec::new();
            let mut total = 0usize;
            for (i, src) in cmd.lines().enumerate() {
                let prefix = if i == 0 { "$ " } else { "  " };
                for piece in wrap(&format!("{prefix}{src}"), body_w) {
                    total += 1;
                    if rows.len() < TOOL_COMMAND_ROWS {
                        rows.push(Line::from(vec![
                            Span::raw(INDENT),
                            Span::styled(piece, cmd_style),
                        ]));
                    }
                }
            }
            out.push_unit(rows, cmd.to_string());
            if total > TOOL_COMMAND_ROWS {
                out.push(dim_line(
                    &format!("{INDENT}… +{} command lines", total - TOOL_COMMAND_ROWS),
                    theme,
                ));
            }
        }
    }

    let Some(output) = tool.output.as_deref().filter(|o| !o.trim().is_empty()) else {
        out.push(dim_line(&format!("{INDENT}(no output)"), theme));
        return;
    };
    let base = Style::default().fg(theme.text_primary);
    let rendered = crate::render::terminal_output::render_terminal_lines(output, base);
    let mut emitted = 0usize;
    let mut total = 0usize;
    for rl in rendered {
        let wrapped = crate::render::wrapping::word_wrap_lines(vec![rl.line], body_w);
        total += wrapped.len();
        if emitted < TOOL_OUTPUT_ROWS {
            let take = (TOOL_OUTPUT_ROWS - emitted).min(wrapped.len());
            let rows: Vec<Line<'static>> = wrapped.into_iter().take(take).map(pad_to).collect();
            emitted += rows.len();
            out.push_unit(rows, rl.plain);
        }
    }
    if total > TOOL_OUTPUT_ROWS {
        out.push(pad_to(Line::from(Span::styled(
            format!("… +{} lines", total - TOOL_OUTPUT_ROWS),
            Style::default().fg(theme.gray),
        ))));
    }
}

/// `seq` read off the front of an events line (`{"seq":N,...`) so lines outside the step skip the JSON parse.
fn leading_seq(line: &str) -> Option<u64> {
    let rest = line.strip_prefix("{\"seq\":")?;
    let end = rest.find(|c: char| !c.is_ascii_digit())?;
    rest[..end].parse().ok()
}

fn parse_conversation_items(
    raw: &str,
    seq_range: Option<(u64, u64)>,
    min_exclusive_seq: Option<u64>,
) -> Vec<ConvItem> {
    let mut items: Vec<ConvItem> = Vec::new();
    // A doubled mirror file repeats each line with the same seq: the first copy wins.
    let mut seen_seq: HashSet<u64> = HashSet::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let prefixed_seq = leading_seq(trimmed);
        if let Some(seq) = prefixed_seq {
            if seq_range.is_some_and(|(start, end)| seq < start || seq > end)
                || min_exclusive_seq.is_some_and(|min| seq <= min)
                || !seen_seq.insert(seq)
            {
                continue;
            }
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if prefixed_seq.is_none()
            && let Some(seq) = val.get("seq").and_then(Value::as_u64)
            && !seen_seq.insert(seq)
        {
            continue;
        }
        let seq = val.get("seq").and_then(Value::as_u64).unwrap_or(0);
        if let Some((start, end)) = seq_range {
            if seq < start || seq > end {
                continue;
            }
        }
        if let Some(min_seq) = min_exclusive_seq {
            if seq <= min_seq {
                continue;
            }
        }
        let Some(msg) = val.get("message") else {
            continue;
        };
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        if method == "_auth/status_update" {
            continue;
        }
        let direction = val.get("direction").and_then(Value::as_str).unwrap_or("");

        if direction == "outbound" && method == "session/prompt" {
            if let Some(prompt_arr) = msg
                .get("params")
                .and_then(|p| p.get("prompt"))
                .and_then(Value::as_array)
            {
                let mut parts = Vec::new();
                for part in prompt_arr {
                    if let Some(t) = part.get("text").and_then(Value::as_str) {
                        if !t.is_empty() {
                            parts.push(t);
                        }
                    }
                }
                if !parts.is_empty() {
                    items.push(ConvItem::Prompt(parts.join("\n")));
                }
            }
            continue;
        }

        if direction == "inbound" && method == "session/update" {
            let Some(update) = msg.get("params").and_then(|p| p.get("update")) else {
                continue;
            };
            let kind = update
                .get("sessionUpdate")
                .and_then(Value::as_str)
                .unwrap_or("");
            match kind {
                "agent_thought_chunk" => {
                    if let Some(text) = update
                        .get("content")
                        .and_then(|c| c.get("text"))
                        .and_then(Value::as_str)
                    {
                        if let Some(ConvItem::Thought(prev)) = items.last_mut() {
                            prev.push_str(text);
                        } else {
                            items.push(ConvItem::Thought(text.to_string()));
                        }
                    }
                }
                "agent_message_chunk" => {
                    if let Some(text) = update
                        .get("content")
                        .and_then(|c| c.get("text"))
                        .and_then(Value::as_str)
                    {
                        if let Some(ConvItem::Message(prev)) = items.last_mut() {
                            prev.push_str(text);
                        } else {
                            items.push(ConvItem::Message(text.to_string()));
                        }
                    }
                }
                "user_message_chunk" => {
                    if let Some(text) = update
                        .get("content")
                        .and_then(|c| c.get("text"))
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                    {
                        items.push(ConvItem::Operator(text.to_string()));
                    }
                }
                "tool_call" | "tool_call_update" => {
                    let id = update
                        .get("toolCallId")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    // A create can repeat (the mirror logs some records twice) and an update can arrive
                    // whose create fell outside the window; both fold into one row per id.
                    let existing = items.iter_mut().rev().find_map(|it| match it {
                        ConvItem::ToolCall(t) if !id.is_empty() && t.id == id => Some(t),
                        _ => None,
                    });
                    match existing {
                        Some(tool) => tool.absorb(update),
                        None => {
                            let mut tool = ConvTool {
                                id: id.to_string(),
                                ..ConvTool::default()
                            };
                            tool.absorb(update);
                            items.push(ConvItem::ToolCall(tool));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    items
}

fn format_trace_event(
    ev: &bundle::TraceEvent,
    base_ms: i64,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let delta_ms = ev.at_ms.saturating_sub(base_ms).max(0) as u64;
    let prefix = format!("+{delta_ms}ms  ");
    let kind_str = format!("{}", ev.kind);
    let mut spans = vec![
        Span::styled(prefix, Style::default().fg(theme.gray_dim)),
        Span::styled(kind_str, Style::default().fg(theme.gray)),
    ];
    if !ev.detail.is_empty() {
        spans.push(Span::styled("  ", Style::default()));
        spans.push(Span::styled(
            ev.detail.clone(),
            Style::default().fg(theme.text_secondary),
        ));
    }
    truncate_line(Line::from(spans), width)
}

/// A section that starts folded: one rule row `▸ label ───` that Enter/Space opens to `▾`.
/// The fold shares the conversation tool spans (id `section:<name>`), so the existing fold,
/// refocus and footer logic apply. The rule's copy unit carries the whole section text while
/// folded, so copying never loses the rows that are hidden.
fn push_foldable(
    out: &mut Rows,
    name: &str,
    label: &str,
    body: Rows,
    width: usize,
    theme: &Theme,
    expanded: &HashSet<String>,
) {
    if body.lines.is_empty() {
        return;
    }
    let id = format!("section:{name}");
    let open = expanded.contains(&id);
    out.push(Line::default());
    let start = out.lines.len();
    let marker = if open { "▾ " } else { "▸ " };
    let label_cut = truncate_str(label, width.saturating_sub(3).max(1));
    let mid = format!("{label_cut} ");
    let used = UnicodeWidthStr::width(marker) + UnicodeWidthStr::width(mid.as_str());
    let trail = "─".repeat(width.saturating_sub(used));
    let rule = Line::from(vec![
        Span::styled(marker, Style::default().fg(theme.accent_tool)),
        Span::styled(
            mid,
            Style::default()
                .fg(theme.gray)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(trail, Style::default().fg(theme.gray_dim)),
    ]);
    let text = if open {
        name.to_string()
    } else {
        format!("{name}\n{}", body.copy_all())
    };
    out.push_unit(vec![rule], text);
    if open {
        out.append_rows(body);
    }
    out.tools.push(ToolSpan {
        start,
        end: out.lines.len(),
        id,
    });
}

fn push_section_rule(
    out: &mut Rows,
    name: &str,
    width: usize,
    theme: &Theme,
) {
    out.push(Line::default());
    let prefix = "── ";
    let mid = format!("{name} ");
    let used = UnicodeWidthStr::width(prefix) + UnicodeWidthStr::width(mid.as_str());
    let rem = width.saturating_sub(used);
    let trail = "─".repeat(rem);
    let rule = Line::from(vec![
        Span::styled(prefix, Style::default().fg(theme.gray_dim)),
        Span::styled(
            mid,
            Style::default()
                .fg(theme.gray)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(trail, Style::default().fg(theme.gray_dim)),
    ]);
    out.push_unit(vec![rule], name.to_string());
}

fn title_row_right(
    glyph: &str,
    glyph_color: Color,
    title: &str,
    right: &str,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let right_w = UnicodeWidthStr::width(right);
    let left_max = if right_w > 0 {
        width.saturating_sub(right_w + 2)
    } else {
        width
    };
    let glyph_part = format!("{glyph} ");
    let glyph_w = UnicodeWidthStr::width(glyph_part.as_str());
    let title_cut = truncate_str(title, left_max.saturating_sub(glyph_w));
    let left_used = glyph_w + UnicodeWidthStr::width(title_cut.as_str());

    let mut spans = vec![
        Span::styled(
            glyph_part,
            Style::default().fg(glyph_color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            title_cut,
            Style::default()
                .fg(theme.text_primary)
                .add_modifier(Modifier::BOLD),
        ),
    ];

    if right_w > 0 && left_used + 1 + right_w <= width {
        let pad = " ".repeat(width - left_used - right_w);
        spans.push(Span::raw(pad));
        spans.push(Span::styled(
            right.to_string(),
            Style::default().fg(theme.gray),
        ));
    }
    Line::from(spans)
}

fn push_wrapped(
    out: &mut Rows,
    text: &str,
    width: usize,
    style: Style,
) {
    for src_line in source_lines(text) {
        let rows: Vec<Line<'static>> = wrap(src_line, width)
            .into_iter()
            .map(|line| Line::from(Span::styled(line, style)))
            .collect();
        out.push_unit(rows, src_line.to_string());
    }
}

fn push_wrapped_capped(
    out: &mut Rows,
    text: &str,
    width: usize,
    max_rows: usize,
    style: Style,
    theme: &Theme,
) {
    let mut emitted = 0usize;
    let mut total = 0usize;
    for src_line in source_lines(text) {
        let wrapped = wrap(src_line, width);
        let line_rows = wrapped.len();
        total += line_rows;
        if emitted < max_rows {
            let take = (max_rows - emitted).min(line_rows);
            let rows: Vec<Line<'static>> = wrapped
                .into_iter()
                .take(take)
                .map(|line| Line::from(Span::styled(line, style)))
                .collect();
            emitted += rows.len();
            out.push_unit(rows, src_line.to_string());
        }
    }
    if total > max_rows {
        let more = total - max_rows;
        out.push(dim_line(&format!("… +{more} more rows"), theme));
    }
}

fn dim_line(text: &str, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        text.to_string(),
        Style::default().fg(theme.gray_dim),
    ))
}

fn truncate_line(line: Line<'static>, width: usize) -> Line<'static> {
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
            let cut = truncate_str(span.content.as_ref(), remaining);
            spans.push(Span::styled(cut, span.style));
            break;
        }
    }
    Line::from(spans)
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

pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for raw_line in text.split('\n') {
        let mut clean = String::with_capacity(raw_line.len());
        for ch in raw_line.chars() {
            if ch == '\t' {
                clean.push_str("    ");
            } else if !ch.is_control() {
                clean.push(ch);
            }
        }
        if clean.is_empty() {
            out.push(String::new());
            continue;
        }

        let mut cur = String::new();
        let mut cur_w = 0usize;

        let mut chars = clean.chars().peekable();
        while let Some(&ch) = chars.peek() {
            if ch == ' ' {
                let mut sp_count = 0usize;
                while chars.peek() == Some(&' ') {
                    chars.next();
                    sp_count += 1;
                }
                if cur.is_empty() {
                    for _ in 0..sp_count {
                        if cur_w + 1 > width {
                            out.push(std::mem::take(&mut cur));
                            cur_w = 0;
                        }
                        cur.push(' ');
                        cur_w += 1;
                    }
                } else if chars.peek().is_some() {
                    if cur_w + sp_count <= width {
                        for _ in 0..sp_count {
                            cur.push(' ');
                        }
                        cur_w += sp_count;
                    } else {
                        out.push(std::mem::take(&mut cur));
                        cur_w = 0;
                    }
                }
            } else {
                let mut word = String::new();
                let mut word_w = 0usize;
                while let Some(&c) = chars.peek() {
                    if c == ' ' {
                        break;
                    }
                    chars.next();
                    word.push(c);
                    word_w += UnicodeWidthChar::width(c).unwrap_or(0);
                }

                if word_w <= width {
                    if cur_w + word_w <= width {
                        cur.push_str(&word);
                        cur_w += word_w;
                    } else {
                        let trimmed = cur.trim_end_matches(' ').to_string();
                        out.push(trimmed);
                        cur = word;
                        cur_w = word_w;
                    }
                } else {
                    if !cur.is_empty() {
                        let trimmed = cur.trim_end_matches(' ').to_string();
                        if !trimmed.is_empty() {
                            out.push(trimmed);
                        }
                        cur.clear();
                        cur_w = 0;
                    }
                    for c in word.chars() {
                        let cw = UnicodeWidthChar::width(c).unwrap_or(0);
                        if cur_w + cw > width && !cur.is_empty() {
                            out.push(std::mem::take(&mut cur));
                            cur_w = 0;
                        }
                        cur.push(c);
                        cur_w += cw;
                    }
                }
            }
        }

        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acpx::bundle::{
        ActionReceipt, ArtifactRef, Conversation, FlowDef, FlowEdge, FlowNode, RunSummary,
        SessionRef, TraceEvent,
    };
    use serde_json::json;

    fn make_test_run(dir: &Path) -> Run {
        Run {
            summary: RunSummary {
                run_id: "run-1".to_string(),
                dir: dir.to_path_buf(),
                flow_name: "feel".to_string(),
                title: "feel: /tmp/test".to_string(),
                status: RunStatus::Running,
                started_ms: 1_000,
                updated_ms: 5_000,
                finished_ms: None,
                current_node: Some("work".to_string()),
                waiting_on: None,
                status_detail: None,
                error: None,
            },
            flow: FlowDef {
                name: "feel".to_string(),
                start_at: "list".to_string(),
                nodes: vec![
                    FlowNode {
                        id: "list".to_string(),
                        kind: NodeKind::Action,
                        summary: None,
                        is_shell: true,
                        ..Default::default()
                    },
                    FlowNode {
                        id: "work".to_string(),
                        kind: NodeKind::Acp,
                        summary: None,
                        is_shell: false,
                        ..Default::default()
                    },
                    FlowNode {
                        id: "review".to_string(),
                        kind: NodeKind::Checkpoint,
                        summary: Some("human review".to_string()),
                        is_shell: false,
                        ..Default::default()
                    },
                ],
                edges: vec![
                    FlowEdge::Simple {
                        from: "list".to_string(),
                        to: "work".to_string(),
                    },
                    FlowEdge::Simple {
                        from: "work".to_string(),
                        to: "review".to_string(),
                    },
                ],
                ..Default::default()
            },
            steps: Vec::new(),
            events: Vec::new(),
            input: json!({"target": "/tmp/test"}),
            sessions: Vec::new(),
        }
    }

    fn buffer_lines(buf: &Buffer) -> Vec<String> {
        let area = buf.area;
        let mut rows = Vec::new();
        for y in area.y..area.y + area.height {
            let mut s = String::new();
            for x in area.x..area.x + area.width {
                s.push_str(buf[(x, y)].symbol());
            }
            rows.push(s.trim_end().to_string());
        }
        rows
    }

    #[test]
    fn test_conversation_filters_seq_range_and_skips_auth_status_update() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let events_path = tmp.path().join("events.ndjson");
        let lines = [
            json!({"seq": 1, "direction": "inbound", "message": {"method": "session/update", "params": {"update": {"sessionUpdate": "agent_message_chunk", "content": {"text": "OUTSIDE_BEFORE"}}}}}),
            json!({"seq": 2, "direction": "inbound", "message": {"method": "_auth/status_update", "params": {"secret": "SUPER_SECRET_TOKEN_123", "update": {"sessionUpdate": "agent_message_chunk", "content": {"text": "SUPER_SECRET_TOKEN_123"}}}}}),
            json!({"seq": 3, "direction": "inbound", "message": {"method": "session/update", "params": {"update": {"sessionUpdate": "agent_message_chunk", "content": {"text": "INSIDE_RANGE"}}}}}),
            json!({"seq": 4, "direction": "inbound", "message": {"method": "session/update", "params": {"update": {"sessionUpdate": "agent_message_chunk", "content": {"text": "OUTSIDE_AFTER"}}}}}),
        ];
        let body = lines
            .iter()
            .map(|v| serde_json::to_string(v).expect("json"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&events_path, body).expect("write");

        let mut run = make_test_run(tmp.path());
        run.sessions.push(SessionRef {
            id: "s1".to_string(),
            handle: "main".to_string(),
            events_path,
            agent_name: None,
        });
        run.steps.push(Step {
            attempt_id: "work#1".to_string(),
            node_id: "work".to_string(),
            kind: NodeKind::Acp,
            outcome: Outcome::Ok,
            started_ms: 1_000,
            finished_ms: 2_000,
            prompt_text: None,
            raw_text: None,
            output: Value::Null,
            error: None,
            agent_name: None,
            action: None,
            conversation: Some(Conversation {
                session_id: "s1".to_string(),
                event_start_seq: 2,
                event_end_seq: 3,
            }),
            stdout: None,
            stderr: None,
            output_artifact: None,
        });

        let mut panel = DetailPanel::new();
        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 25));
        panel.render(
            &mut buf,
            Rect::new(0, 0, 80, 25),
            &run,
            &DetailTarget::Step(0),
            &Theme::default(),
            5_000,
        );
        let full = buffer_lines(&buf).join("\n");
        assert!(full.contains("INSIDE_RANGE"));
        assert!(!full.contains("OUTSIDE_BEFORE"));
        assert!(!full.contains("OUTSIDE_AFTER"));
        assert!(!full.contains("SUPER_SECRET_TOKEN_123"));
    }

    #[test]
    fn test_missing_events_file_renders_dim_row() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mut run = make_test_run(tmp.path());
        run.sessions.push(SessionRef {
            id: "s1".to_string(),
            handle: "main".to_string(),
            events_path: tmp.path().join("does-not-exist.ndjson"),
            agent_name: None,
        });
        run.steps.push(Step {
            attempt_id: "work#1".to_string(),
            node_id: "work".to_string(),
            kind: NodeKind::Acp,
            outcome: Outcome::Ok,
            started_ms: 1_000,
            finished_ms: 2_000,
            prompt_text: None,
            raw_text: None,
            output: Value::Null,
            error: None,
            agent_name: None,
            action: None,
            conversation: Some(Conversation {
                session_id: "s1".to_string(),
                event_start_seq: 1,
                event_end_seq: 5,
            }),
            stdout: None,
            stderr: None,
            output_artifact: None,
        });

        let mut panel = DetailPanel::new();
        let mut buf = Buffer::empty(Rect::new(0, 0, 80, 20));
        panel.render(
            &mut buf,
            Rect::new(0, 0, 80, 20),
            &run,
            &DetailTarget::Step(0),
            &Theme::default(),
            5_000,
        );
        let full = buffer_lines(&buf).join("\n");
        assert!(full.contains("── Conversation"));
        assert!(full.contains("unavailable"));
    }

    /// A run waiting at checkpoint `review`, whose last step offers two choices.
    fn waiting_gate_run(dir: &Path) -> Run {
        let mut run = make_test_run(dir);
        run.summary.status = RunStatus::Waiting;
        run.summary.waiting_on = Some("review".to_string());
        run.summary.status_detail = Some("land it, or send it back?".to_string());
        for (id, node, kind, output) in [
            ("list#1", "list", NodeKind::Action, json!({"ok": true})),
            (
                "review#1",
                "review",
                NodeKind::Checkpoint,
                json!({"next": {"ship": "deploy.flow.ts", "abort": "rollback.flow.ts"}}),
            ),
        ] {
            run.steps.push(Step {
                attempt_id: id.to_string(),
                node_id: node.to_string(),
                kind,
                outcome: Outcome::Ok,
                started_ms: 1_000,
                finished_ms: 1_100,
                prompt_text: None,
                raw_text: None,
                output,
                error: None,
                agent_name: None,
                action: None,
                conversation: None,
                stdout: None,
                stderr: None,
                output_artifact: None,
            });
        }
        run
    }

    fn panel_text(
        run: &Run,
        target: &DetailTarget,
        answered: Option<&str>,
    ) -> String {
        let mut panel = DetailPanel::new();
        panel.set_answered(answered);
        let area = Rect::new(0, 0, 90, 35);
        let mut buf = Buffer::empty(area);
        panel.render(&mut buf, area, run, target, &Theme::default(), 5_000);
        buffer_lines(&buf).join("\n")
    }

    #[test]
    fn answered_gate_with_unknown_choice_ticks_nothing() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let run = waiting_gate_run(tmp.path());
        let text = panel_text(&run, &DetailTarget::Step(1), Some(""));
        assert!(text.contains("✓ review"));
        assert!(text.contains("  ship → deploy.flow.ts"));
        assert!(!text.contains("✓ ship") && !text.contains("✓ abort"));
        assert!(!text.contains("[1]"));
    }

    #[test]
    fn answer_arriving_redraws_a_cached_panel() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let run = waiting_gate_run(tmp.path());
        let mut panel = DetailPanel::new();
        let area = Rect::new(0, 0, 90, 35);
        let theme = Theme::default();
        let mut buf = Buffer::empty(area);
        panel.render(&mut buf, area, &run, &DetailTarget::Step(1), &theme, 5_000);
        assert!(buffer_lines(&buf).join("\n").contains("[1] abort"));

        panel.set_answered(Some("abort"));
        let mut buf = Buffer::empty(area);
        panel.render(&mut buf, area, &run, &DetailTarget::Step(1), &theme, 5_000);
        let text = buffer_lines(&buf).join("\n");
        assert!(text.contains("✓ abort → rollback.flow.ts"));
        assert!(!text.contains("[1]"));
    }

    #[test]
    fn wrapped_failure_line_copies_exact_source_on_second_row() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mut run = make_test_run(tmp.path());
        let long_path =
            "/workspace/crates/codegen/xai-grok-pager/src/views/acpx_modal/detail.rs";
        assert!(long_path.len() >= 70);
        let err_rel = "artifacts/stderr.txt";
        let err_path = tmp.path().join(err_rel);
        std::fs::create_dir_all(err_path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&err_path, format!("{long_path}\nsecond failure line\n")).expect("write");

        run.steps.push(Step {
            attempt_id: "list#1".to_string(),
            node_id: "list".to_string(),
            kind: NodeKind::Action,
            outcome: Outcome::Failed,
            started_ms: 1_000,
            finished_ms: 2_000,
            prompt_text: None,
            raw_text: None,
            output: json!(long_path),
            error: None,
            agent_name: None,
            action: None,
            conversation: None,
            stdout: None,
            stderr: Some(ArtifactRef {
                path: err_rel.to_string(),
                media_type: "text/plain".to_string(),
                bytes: (long_path.len() + 21) as u64,
            }),
            output_artifact: None,
        });

        let mut panel = DetailPanel::new();
        let area = Rect::new(0, 0, 32, 30);
        let mut buf = Buffer::empty(area);
        panel.render(
            &mut buf,
            area,
            &run,
            &DetailTarget::Step(0),
            &Theme::default(),
            5_000,
        );
        // The wrapped rows live in the stderr section, which starts folded.
        panel.expanded.insert("section:stderr".to_string());
        panel.cache_key = None;
        panel.render(
            &mut buf,
            area,
            &run,
            &DetailTarget::Step(0),
            &Theme::default(),
            5_000,
        );
        panel.set_focused(true);

        // Find the wrapped rows produced for the 70-character path in Result and stderr.
        let matching_rows: Vec<usize> = panel
            .lines
            .iter()
            .enumerate()
            .filter_map(|(idx, line)| {
                let text = line_plain_text(line);
                if text.starts_with("/workspace/crates/codegen/") {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect();
        assert!(!matching_rows.is_empty(), "expected wrapped path rows");
        for first_row in matching_rows {
            // Second wrapped row belongs to the same copy unit as the first row.
            panel.cursor = first_row + 1;
            assert_eq!(panel.copy_selection().as_deref(), Some(long_path));
        }

        // Visual range over the wrapped path unit and the next unit copies each unit once.
        let stderr_path_row = panel
            .lines
            .iter()
            .enumerate()
            .rposition(|(_, line)| line_plain_text(line).starts_with("/workspace/crates/codegen/"))
            .expect("stderr path row");
        // The Failure section repeats the line earlier; take the stderr occurrence.
        let second_line_row = panel
            .lines
            .iter()
            .rposition(|line| line_plain_text(line) == "second failure line")
            .expect("second failure line row");
        assert!(second_line_row > stderr_path_row + 1);
        panel.cursor = stderr_path_row + 1;
        assert!(panel.toggle_visual());
        panel.cursor = second_line_row;
        assert_eq!(
            panel.copy_selection().as_deref(),
            Some(format!("{long_path}\nsecond failure line").as_str())
        );

        // Copying all units omits section-rule dashes.
        let all = panel.copy_all().expect("copy all");
        assert!(all.contains(long_path));
        assert!(all.contains("Result"));
        assert!(all.contains("stderr"));
        assert!(!all.contains('─'), "copied text must not include rule dashes:\n{all}");
    }

    /// Tool records from the claude session of run piw-20261210T091208195Z-traces-views-full
    /// (`sessions/main/events.ndjson`): every tool record of apply_review_fixes (seq 1701-1793) plus single calls
    /// from other steps (Read, grep, ToolSearch, a failed `bash`, a placeholder create, a repeated create).
    /// Record shapes are verbatim; long outputs are cut to their first lines (seq 1710 keeps 30) to keep the file small.
    const CLAUDE_TOOL_EVENTS: &str = include_str!("fixtures/claude_tool_calls.ndjson");

    #[test]
    fn doubled_mirror_conversation_lists_each_line_once() {
        // Real session file of a run two groks mirrored at once: seqs 1-4 each written twice.
        let raw = include_str!("../../piw/fixtures/doubled_session_events.ndjson");
        let items = parse_conversation_items(raw, None, None);
        let prompts = items.iter().filter(|i| matches!(i, ConvItem::Prompt(_))).count();
        let messages = items.iter().filter(|i| matches!(i, ConvItem::Message(_))).count();
        assert_eq!((prompts, messages), (3, 3));
        let warm_up_only = parse_conversation_items(raw, Some((1, 2)), None);
        assert_eq!(warm_up_only.len(), 2, "the first step's range is one prompt and one reply");
    }

    fn tools_in(seq: (u64, u64)) -> Vec<ConvTool> {
        parse_conversation_items(CLAUDE_TOOL_EVENTS, Some(seq), None)
            .into_iter()
            .filter_map(|it| match it {
                ConvItem::ToolCall(t) => Some(t),
                _ => None,
            })
            .collect()
    }

    fn row_text(tool: &ConvTool, width: usize) -> String {
        tool_row_line(tool, false, width, &Theme::default())
            .spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect()
    }

    #[test]
    fn grep_row_merges_raw_input_across_updates() {
        let tools = tools_in((870, 875));
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].label(), "Search");
        assert_eq!(
            tools[0].detail(),
            "\"hook_execution\" in /Users/sab-mini/repos/grok-build-traces-wf/crates/codegen"
        );
        assert_eq!(tools[0].status, "completed");
    }

    #[test]
    fn tool_search_list_output_and_failed_bash_are_kept() {
        let ts = tools_in((1136, 1138));
        assert_eq!(ts[0].label(), "ToolSearch");
        assert!(ts[0].output.as_deref().unwrap().contains("mcp__workflow__workflow"));

        let bash = tools_in((299, 300));
        assert_eq!(bash[0].label(), "bash");
        assert_eq!(bash[0].status, "failed");
        assert!(bash[0].detail().starts_with("<tool_use_error>Error: No such tool available: bash."));
    }

    #[test]
    fn leading_seq_skips_parse_but_keeps_unprefixed_lines() {
        assert_eq!(leading_seq("{\"seq\":1596,\"at\":\"x\"}"), Some(1596));
        assert_eq!(leading_seq("{\"at\":\"x\",\"seq\":3}"), None);
    }

    #[test]
    fn whole_events_file_is_read_so_early_steps_have_a_conversation() {
        // A file bigger than the old 512 KB tail: the early step's lines sit at the front.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.ndjson");
        let mut body = String::new();
        body.push_str(CLAUDE_TOOL_EVENTS.lines().find(|l| l.starts_with("{\"seq\":499,")).unwrap());
        body.push('\n');
        let filler = format!(
            "{{\"seq\":9000,\"direction\":\"inbound\",\"message\":{{\"method\":\"noop\",\"pad\":\"{}\"}}}}\n",
            "x".repeat(4096)
        );
        while body.len() < 700 * 1024 {
            body.push_str(&filler);
        }
        std::fs::write(&path, body).unwrap();
        let mut out = Rows::new();
        append_conversation(&mut out, &path, Some((499, 501)), None, 80, &Theme::default(), &HashSet::new());
        let text: Vec<String> = out
            .lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        assert!(text.iter().any(|l| l.starts_with("▸ Read")), "{text:?}");
    }

    fn conv_rows(seq: (u64, u64), expanded: &[&str]) -> Rows {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.ndjson");
        std::fs::write(&path, CLAUDE_TOOL_EVENTS).unwrap();
        let set: HashSet<String> = expanded.iter().map(|s| s.to_string()).collect();
        let mut out = Rows::new();
        append_conversation(&mut out, &path, Some(seq), None, 100, &Theme::default(), &set);
        out
    }

    fn plain_rows(rows: &Rows) -> Vec<String> {
        rows.lines.iter().map(line_plain_text).collect()
    }

    #[test]
    fn mirror_content_text_block_is_the_tool_output() {
        // What the mirror now writes for a text result instead of a bare rawOutput string.
        let update = json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "t",
            "status": "completed",
            "content": [{ "type": "content", "content": { "type": "text", "text": "M a.rs\n" } }]
        });
        assert_eq!(tool_output_text(&update).as_deref(), Some("M a.rs\n"));
    }

    #[test]
    fn folded_section_is_one_rule_row_and_copies_its_full_text() {
        let theme = Theme::default();
        let mut body = Rows::new();
        push_wrapped(&mut body, "one", 40, Style::default());
        push_wrapped(&mut body, "two", 40, Style::default());
        let mut folded = Rows::new();
        push_foldable(&mut folded, "stdout", "stdout", body, 40, &theme, &HashSet::new());
        assert_eq!(folded.lines.len(), 2, "blank line plus the rule");
        assert!(line_plain_text(&folded.lines[1]).starts_with("▸ stdout"));
        assert_eq!(folded.copy_all(), "\nstdout\none\ntwo");

        let mut body = Rows::new();
        push_wrapped(&mut body, "one", 40, Style::default());
        push_wrapped(&mut body, "two", 40, Style::default());
        let mut open_ids = HashSet::new();
        open_ids.insert("section:stdout".to_string());
        let mut open = Rows::new();
        push_foldable(&mut open, "stdout", "stdout", body, 40, &theme, &open_ids);
        assert_eq!(open.lines.len(), 4);
        assert!(line_plain_text(&open.lines[1]).starts_with("▾ stdout"));
        assert_eq!(open.copy_all(), folded.copy_all());
    }

    #[test]
    fn tool_calls_are_counted_once_each_against_the_limit() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("events.ndjson");
        let line = |seq: u64, kind: &str, id: &str| {
            json!({"seq": seq, "direction": "inbound", "message": {"method": "session/update",
                "params": {"update": {"sessionUpdate": kind, "toolCallId": id, "title": "Bash"}}}})
            .to_string()
        };
        let rows = [
            line(1, "tool_call", "a"),
            line(2, "tool_call_update", "a"),
            line(3, "tool_call", "b"),
            line(4, "tool_call_update", "b"),
            line(5, "tool_call", "c"),
        ];
        std::fs::write(&path, rows.join("\n")).expect("write");
        assert_eq!(count_tool_calls(&path, None, None), 3);
        assert_eq!(count_tool_calls(&path, Some((1, 4)), None), 2);
        assert_eq!(count_tool_calls(&path, None, Some(4)), 1);
        assert_eq!(tool_call_fact(62, Some(200)).as_deref(), Some("62 of 200 calls"));
        assert_eq!(tool_call_fact(62, None).as_deref(), Some("62 calls"));
        assert_eq!(tool_call_fact(0, None), None);
    }

}
