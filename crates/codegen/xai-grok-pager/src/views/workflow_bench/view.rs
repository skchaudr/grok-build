//! The bench's panels: the steps, the selected step's prompt, its settings, and the workflow's
//! recent runs. Each stands on its own, and those that are on share the space.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;
use xai_grok_pager_render::theme::Theme;

use super::{BenchState, MARKER, ROWS, Row, put, row_value};
use crate::views::panels::{self, PanelSpec};
use crate::views::workflow_library::LastResult;
use crate::views::workflow_source::{SettingValue, Step, StepKind};
use crate::views::workflow_workbench::library_result_style;

const PANEL_STEPS: usize = 0;
const PANEL_PROMPT: usize = 1;
const PANEL_SETTINGS: usize = 2;
pub(super) const PANEL_RUNS: usize = 3;

/// The workflow screen's panels (docs/workflow-bench-screens.md).
pub(super) static BENCH_PANELS: [PanelSpec; 4] = [
    PanelSpec { key: '1', id: "steps", label: "Steps", starts_on: true },
    PanelSpec { key: '2', id: "prompt", label: "Prompt", starts_on: true },
    PanelSpec { key: '3', id: "settings", label: "Step settings", starts_on: true },
    PanelSpec { key: '4', id: "runs", label: "Recent runs", starts_on: false },
];

/// A setting takes this much width; up to three sit side by side.
const CELL_W: usize = 23;
const CELL_LABEL_W: u16 = 11;

/// One past run of this workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunLine {
    /// None when the run's state is not known.
    pub result: Option<LastResult>,
    pub started: String,
    pub run_id: String,
}

fn put_at(buf: &mut Buffer, area: Rect, y: u16, offset: u16, text: &str, style: Style) {
    if offset < area.width {
        put(buf, area.x + offset, y, area.width - offset, text, style);
    }
}

/// Break text into rows no wider than `width`, at spaces. A word wider than a row is broken
/// where the row ends, so nothing is cut at the edge.
pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r').replace('\t', "  ");
        let mut row = String::new();
        for word in line.split(' ') {
            if !row.is_empty() && row.width() + 1 + word.width() > width {
                out.push(std::mem::take(&mut row));
            }
            if !row.is_empty() {
                row.push(' ');
            }
            for ch in word.chars() {
                let ch_w = ch.encode_utf8(&mut [0u8; 4]).width();
                if !row.is_empty() && row.width() + ch_w > width {
                    out.push(std::mem::take(&mut row));
                }
                row.push(ch);
            }
        }
        out.push(row);
    }
    out
}

impl BenchState {
    /// The rows each panel has to show, so one with little leaves its space to the others.
    fn panel_wants(&self, area: Rect) -> Vec<(usize, u16)> {
        const RUNS_ROWS: u16 = 3;
        let rows = |count: usize| u16::try_from(count.max(1)).unwrap_or(u16::MAX);
        let width = usize::from(self.panels.inner_width(area)).max(1);
        let lines = |text: &str| -> usize {
            text.lines().map(|line| line.chars().count().div_ceil(width).max(1)).sum()
        };
        let step = self.steps.get(self.selected);
        let code = step.is_some_and(|step| step.kind == StepKind::Code);
        // One cell per setting and per tool of the step, up to three side by side.
        let cells = step.map_or(ROWS.len(), |step| self.setting_cells(step).len());
        let settings = cells.div_ceil((width / CELL_W).clamp(1, 3));
        let steps = match &self.problem {
            Some(problem) => lines(problem),
            None => self.steps.len(),
        };
        let prompt = match step.map(|step| &step.prompt) {
            Some(SettingValue::Literal(text)) => lines(text),
            Some(_) => 3,
            None => 1,
        };
        (0..BENCH_PANELS.len())
            .map(|index| {
                let want = match index {
                    PANEL_STEPS => rows(steps),
                    PANEL_PROMPT => rows(prompt),
                    PANEL_SETTINGS if code => 1,
                    PANEL_SETTINGS => rows(settings),
                    _ => RUNS_ROWS,
                };
                (index, want)
            })
            .collect()
    }

    /// The panels that are on share `area`, each by what it has to show.
    pub(super) fn render_panels(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let dim = Style::default().fg(theme.gray);
        let wants = self.panel_wants(area);
        let layout = self.panels.layout_weighted(area, &wants);
        if layout.shown.is_empty() {
            let text = if layout.hidden > 0 {
                "The window is too small to show the panels."
            } else {
                "Every panel is off."
            };
            put(buf, area.x + 1, area.y, area.width.saturating_sub(2), text, dim);
            return;
        }
        for &(index, rect) in &layout.shown {
            let title = self.panel_title(index);
            let key = BENCH_PANELS[index].key;
            let inner = panels::frame(buf, rect, key, &title, index == PANEL_STEPS, theme);
            if inner.width == 0 || inner.height == 0 {
                continue;
            }
            match index {
                PANEL_STEPS => self.render_steps(buf, inner, theme),
                PANEL_PROMPT => self.render_prompt(buf, inner, theme),
                PANEL_SETTINGS => self.render_settings(buf, inner, theme),
                _ => self.render_runs(buf, inner, theme),
            }
        }
        if layout.hidden > 0 {
            let text = format!(
                "Not shown, the window is too short: {}",
                self.panels.hidden_labels(&layout).join(", ")
            );
            let y = area.y + area.height - 1;
            put(buf, area.x + 1, y, area.width.saturating_sub(2), &text, dim);
        }
    }

    fn panel_title(&self, index: usize) -> String {
        let label = BENCH_PANELS[index].label;
        match (index, self.steps.get(self.selected)) {
            (PANEL_STEPS, _) => format!("{label} \u{00B7} {}", self.name),
            (PANEL_PROMPT, Some(step)) if matches!(step.prompt, SettingValue::Code(_)) => {
                format!("{label} \u{00B7} {} \u{00B7} built by code", step.id)
            }
            (PANEL_PROMPT | PANEL_SETTINGS, Some(step)) => format!("{label} \u{00B7} {}", step.id),
            _ => label.to_string(),
        }
    }

    /// The steps in run order; the selected one stays in view.
    fn render_steps(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let dim = Style::default().fg(theme.gray);
        let rows = area.height as usize;
        if let Some(problem) = &self.problem {
            let warning = Style::default().fg(theme.warning);
            for (offset, line) in wrap(problem, area.width as usize).iter().take(rows).enumerate() {
                put(buf, area.x, area.y + offset as u16, area.width, line, warning);
            }
            return;
        }
        if self.steps.is_empty() {
            put(buf, area.x, area.y, area.width, "No steps yet.", dim);
            return;
        }
        if self.selected < self.scroll {
            self.scroll = self.selected;
        }
        if self.selected >= self.scroll + rows {
            self.scroll = self.selected + 1 - rows;
        }
        self.scroll = self.scroll.min(self.steps.len().saturating_sub(rows));
        panels::more(buf, area, self.scroll, self.steps.len(), theme);
        let tag_at = (2 + self.steps.iter().map(|s| s.id.width()).max().unwrap_or(0) + 2) as u16;
        for (i, step) in self.steps.iter().enumerate().skip(self.scroll).take(rows) {
            let y = area.y + (i - self.scroll) as u16;
            let selected = i == self.selected;
            if selected {
                put(buf, area.x, y, 1, MARKER, Style::default().fg(theme.accent_assistant));
            }
            let style = if selected {
                Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text_secondary)
            };
            put_at(buf, area, y, 2, &step.id, style);
            if step.kind == StepKind::Code {
                put_at(buf, area, y, tag_at, "code", dim);
            }
        }
    }

    /// The selected step's prompt: its text, or the code that builds it.
    fn render_prompt(&self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let dim = Style::default().fg(theme.gray);
        let text = Style::default().fg(theme.text_primary);
        let Some(step) = self.steps.get(self.selected) else {
            put(buf, area.x, area.y, area.width, "No step is selected.", dim);
            return;
        };
        let (body, style) = match (step.kind, &step.prompt) {
            (StepKind::Code, _) => ("Runs code, not an agent. Change it in the workflow file.", dim),
            (_, SettingValue::Unset) => ("No prompt.", dim),
            (_, SettingValue::Literal(t)) if t.trim().is_empty() => ("No prompt.", dim),
            (_, SettingValue::Literal(t) | SettingValue::Code(t)) => (t.as_str(), text),
        };
        let lines = wrap(body, area.width as usize);
        let rows = area.height as usize;
        let shown = if lines.len() > rows { rows.saturating_sub(1) } else { lines.len() };
        for (offset, line) in lines.iter().take(shown).enumerate() {
            put(buf, area.x, area.y + offset as u16, area.width, line, style);
        }
        if lines.len() > shown {
            let more = format!(
                "{} more lines; Prompt in the step's settings opens all of it",
                lines.len() - shown
            );
            put(buf, area.x, area.y + shown as u16, area.width, &more, dim);
        }
    }

    /// The harness as the file names it; a step with no `agent` key runs in Pi.
    pub(super) fn harness_of(&self, step: &Step) -> String {
        match self.harness.get(&step.id) {
            Some(harness) => harness.clone(),
            None if step.claude => "claude".to_string(),
            None => "pi".to_string(),
        }
    }

    /// Name, value, and whether the value is drawn dim: the model, harness and session, every
    /// tool the step has, its Bash and its call limit.
    fn setting_cells(&self, step: &Step) -> Vec<(String, String, bool)> {
        let cell = |row: Row| {
            let (value, dim) = row_value(step, row);
            (row.label().to_string(), value, dim)
        };
        let mut cells = vec![
            cell(Row::Model),
            ("Harness".to_string(), self.harness_of(step), false),
            cell(Row::Session),
        ];
        for name in super::shown_tools(step) {
            let (value, dim) = super::flag_text(step, &name);
            cells.push((name, value, dim));
        }
        cells.push(cell(Row::Bash));
        cells.push(cell(Row::CallLimit));
        cells
    }

    /// The selected step's model, harness, session, tools and call limit.
    fn render_settings(&self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let dim = Style::default().fg(theme.gray);
        let Some(step) = self.steps.get(self.selected) else {
            put(buf, area.x, area.y, area.width, "No step is selected.", dim);
            return;
        };
        if step.kind == StepKind::Code {
            put(buf, area.x, area.y, area.width, "Runs code, not an agent; it has no settings.", dim);
            return;
        }
        let cells = self.setting_cells(step);
        let cols = (area.width as usize / CELL_W).clamp(1, 3);
        let cell_w = area.width as usize / cols;
        let rows = area.height as usize;
        let fits = cells.len() <= cols * rows;
        let shown = if fits { cells.len() } else { cols * rows.saturating_sub(1) };
        let value_w = (cell_w as u16).saturating_sub(CELL_LABEL_W + 1);
        for (n, (label, value, is_dim)) in cells.iter().take(shown).enumerate() {
            let x = area.x + ((n % cols) * cell_w) as u16;
            let y = area.y + (n / cols) as u16;
            put(buf, x, y, CELL_LABEL_W, label, Style::default().fg(theme.text_secondary));
            let style = if *is_dim { dim } else { Style::default().fg(theme.text_primary) };
            put(buf, x + CELL_LABEL_W, y, value_w, value, style);
        }
        if !fits {
            let text = format!("{} more; turn a panel off to see them", cells.len() - shown);
            put(buf, area.x, area.y + area.height - 1, area.width, &text, dim);
        }
    }

    /// This workflow's runs, newest first.
    fn render_runs(&self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let dim = Style::default().fg(theme.gray);
        if self.runs.is_empty() {
            put(buf, area.x, area.y, area.width, "Never run.", dim);
            return;
        }
        for (offset, run) in self.runs.iter().take(area.height as usize).enumerate() {
            let y = area.y + offset as u16;
            let label = run.result.map_or("unknown", LastResult::label);
            put(buf, area.x, y, area.width, label, library_result_style(run.result, theme));
            put_at(buf, area, y, 11, &run.started, dim);
            put_at(buf, area, y, 19, &run.run_id, dim);
        }
    }
}
