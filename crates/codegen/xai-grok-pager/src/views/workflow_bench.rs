//! The workflow bench, the one screen for a workflow: panels for its steps, the selected step's
//! prompt and settings and its recent runs, a settings popup over them, and a full-text editor
//! for a step's prompt. It holds the workflow text and never touches the workflow file;
//! the pager saves what `BenchOutcome::Save` hands back.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use std::collections::HashMap;
use std::path::PathBuf;
use xai_grok_pager_render::theme::Theme;

use super::action_menu::MenuItem;
use super::panels::{Panels, PanelsKey};
use super::workflow_source::{self, Setting, SettingValue, Step};

mod view;

pub use view::RunLine;
use view::BENCH_PANELS;

// A Claude step spells its tools with capitals; a Pi step (no `agent` key) in lower case.
const TOOL_READ: &str = "Read";
const TOOL_EDIT: &str = "Edit";
const TOOL_BASH: &str = "Bash";
/// The most rows a notice takes at the bottom.
const NOTICE_ROWS: usize = 3;
const TOOL_BASH_GORTEX: &str = "Bash(ssh sab-air gortex:*)";

const HARNESS_CLAUDE: &str = "claude";
const HARNESS_PI: &str = "pi";
/// The harnesses the settings popup switches between. A Pi step is one with no `agent` key.
const HARNESSES: [&str; 2] = [HARNESS_CLAUDE, HARNESS_PI];

const MODELS: [&str; 5] = ["sonnet", "opus", "haiku", "fable", ""];
/// Session names offered besides the ones already used in the file; empty is a fresh session.
const SESSION: &str = "work";
const CALL_LIMIT_STEP: u32 = 5;
const CALL_LIMIT_MAX: u32 = 100;

/// The settings popup is at least this wide; it is as tall as its rows and notes.
const POPUP_W: u16 = 44;
/// The least width of the names in the settings popup, with the gap after them.
const LABEL_W: u16 = 13;
/// The most rows a note takes; a longer one ends in an ellipsis.
const POPUP_NOTE_MAX: usize = 8;

const MARKER: &str = "\u{25B8}";
const CURSOR: &str = "\u{258F}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BenchOutcome {
    Unchanged,
    Changed,
    Save(String),
    Close,
    Run,
    /// Ask for a name and copy the file under it.
    Duplicate,
    /// Ask for a new name for this workflow.
    Rename,
    /// Draft a request for an agent to change this workflow.
    Design,
    /// Ask, then delete this workflow's file.
    Delete,
    /// Open the list of all runs.
    AllRuns,
    /// Open the list of all runs on its sessions.
    Sessions,
    /// Keep and save this theme; the panel popup stays open.
    Theme(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Model,
    Session,
    /// One tool of the step, by its place in the popup's list of them.
    Tool(usize),
    Bash,
    CallLimit,
    Harness,
    Prompt,
}

/// The rows every agent step has. Its tools, one row each, go after Session.
const ROWS: [Row; 6] =
    [Row::Model, Row::Session, Row::Bash, Row::CallLimit, Row::Harness, Row::Prompt];
const ROWS_BEFORE_TOOLS: usize = 2;

impl Row {
    fn label(self) -> &'static str {
        match self {
            Row::Model => "Model",
            Row::Session => "Session",
            Row::Tool(_) => "Tool",
            Row::Bash => "Bash",
            Row::CallLimit => "Call limit",
            Row::Harness => "Harness",
            Row::Prompt => "Prompt",
        }
    }
}

/// What a step had before it was switched away, so a switch comes back to it.
#[derive(Debug, Clone, Default)]
struct Kept {
    /// Its Bash limit, such as `Bash(rg:*)`.
    limits: Vec<String>,
    /// Every tool its settings have offered, so one turned off can be turned on again.
    tools: Vec<String>,
    /// The Bash entries it had as a Claude step, when it was last switched to Pi.
    claude_bash: Vec<String>,
}

#[derive(Debug, Clone)]
struct Popup {
    row: usize,
    /// Digits being typed into Call limit.
    typing: Option<String>,
    /// A Code value is selected and Space has asked once.
    confirm: bool,
    /// The step's tools other than Bash, one row each, as the file spells them.
    tools: Vec<String>,
    /// The shared list the step's tools come from, when the file names one (`WORK_TOOLS`).
    shared_tools: Option<String>,
    /// The code that computes the step's tools, when they cannot be read.
    tools_code: Option<String>,
    /// Why the last change was refused.
    error: Option<String>,
    /// The step's harness, named in the title.
    harness: String,
}

impl Popup {
    fn at(row: usize) -> Self {
        Self {
            row,
            typing: None,
            confirm: false,
            tools: Vec::new(),
            shared_tools: None,
            tools_code: None,
            error: None,
            harness: String::new(),
        }
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows = ROWS[..ROWS_BEFORE_TOOLS].to_vec();
        rows.extend((0..self.tools.len()).map(Row::Tool));
        rows.extend_from_slice(&ROWS[ROWS_BEFORE_TOOLS..]);
        rows
    }

    fn label(&self, row: Row) -> &str {
        match row {
            Row::Tool(index) => self.tools.get(index).map_or("", String::as_str),
            other => other.label(),
        }
    }
}

#[derive(Debug, Clone)]
struct Editor {
    step: String,
    lines: Vec<String>,
    original: String,
    row: usize,
    col: usize,
    top: usize,
    /// The prompt is built by code and this is that code; saving writes it back as code.
    code: bool,
    /// The function of the file being edited, when the prompt's code calls one.
    function: Option<String>,
}

fn byte_at(s: &str, col: usize) -> usize {
    s.char_indices().nth(col).map(|(i, _)| i).unwrap_or(s.len())
}

impl Editor {
    fn new(step: &str, text: &str, code: bool) -> Self {
        let mut lines: Vec<String> = text.split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        Self {
            step: step.to_string(),
            lines,
            original: text.to_string(),
            row: 0,
            col: 0,
            top: 0,
            code,
            function: None,
        }
    }

    fn text(&self) -> String {
        self.lines.join("\n")
    }

    fn line_len(&self, row: usize) -> usize {
        self.lines.get(row).map_or(0, |l| l.chars().count())
    }

    fn insert_char(&mut self, c: char) {
        let line = &mut self.lines[self.row];
        let at = byte_at(line, self.col);
        line.insert(at, c);
        self.col += 1;
    }

    fn newline(&mut self) {
        let line = &mut self.lines[self.row];
        let at = byte_at(line, self.col);
        let rest = line.split_off(at);
        self.lines.insert(self.row + 1, rest);
        self.row += 1;
        self.col = 0;
    }

    fn backspace(&mut self) {
        if self.col > 0 {
            let line = &mut self.lines[self.row];
            let at = byte_at(line, self.col - 1);
            line.remove(at);
            self.col -= 1;
        } else if self.row > 0 {
            let current = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.line_len(self.row);
            self.lines[self.row].push_str(&current);
        }
    }

    fn delete(&mut self) {
        if self.col < self.line_len(self.row) {
            let line = &mut self.lines[self.row];
            let at = byte_at(line, self.col);
            line.remove(at);
        } else if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
        }
    }

    fn insert_text(&mut self, text: &str) {
        for c in text.chars() {
            match c {
                '\n' => self.newline(),
                '\r' => {}
                c => self.insert_char(c),
            }
        }
    }

    fn left(&mut self) {
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 {
            self.row -= 1;
            self.col = self.line_len(self.row);
        }
    }

    fn right(&mut self) {
        if self.col < self.line_len(self.row) {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = 0;
        }
    }

    fn up(&mut self) {
        if self.row > 0 {
            self.row -= 1;
            self.col = self.col.min(self.line_len(self.row));
        }
    }

    fn down(&mut self) {
        if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = self.col.min(self.line_len(self.row));
        }
    }
}

enum Mode {
    Steps,
    Popup(Popup),
    Editor(Editor),
    Add(String),
    Remove,
}

pub struct BenchState {
    name: String,
    source: String,
    steps: Vec<Step>,
    problem: Option<String>,
    selected: usize,
    scroll: usize,
    mode: Mode,
    notice: Option<String>,
    select_after: Option<String>,
    /// Each step's harness, as the file names it.
    harness: HashMap<String, String>,
    /// What each step had before it was switched away: its Bash limit and the tools offered.
    kept_limits: HashMap<String, Kept>,
    panels: Panels,
    runs: Vec<RunLine>,
}

fn is_plain(key: &KeyEvent) -> bool {
    !key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
}

fn literal(value: &SettingValue) -> Option<&str> {
    match value {
        SettingValue::Literal(s) => Some(s.as_str()),
        _ => None,
    }
}

fn next_choice<S: AsRef<str>>(choices: &[S], current: Option<&str>) -> String {
    let next = match current.and_then(|c| choices.iter().position(|x| x.as_ref() == c)) {
        Some(i) => (i + 1) % choices.len(),
        None => 0,
    };
    choices[next].as_ref().to_string()
}

fn stepped_limit(value: &SettingValue) -> String {
    let current: u32 = literal(value).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    let next = (current / CALL_LIMIT_STEP + 1) * CALL_LIMIT_STEP;
    if next > CALL_LIMIT_MAX {
        String::new()
    } else {
        next.to_string()
    }
}

fn typed_limit(text: &str) -> String {
    match text.trim().parse::<u32>() {
        Ok(0) | Err(_) => String::new(),
        Ok(n) => n.to_string(),
    }
}

fn has(tools: &[String], name: &str) -> bool {
    tools.iter().any(|t| t == name)
}

/// The step's own spelling of a tool name.
fn spell(claude: bool, name: &str) -> String {
    if claude {
        name.to_string()
    } else {
        name.to_lowercase()
    }
}

fn is_bash(claude: bool, tool: &str) -> bool {
    tool == spell(claude, TOOL_BASH) || (claude && tool.starts_with("Bash("))
}

/// A Claude step's `Bash(...)` entries: what its Bash is limited to.
fn bash_limits(claude: bool, tools: &[String]) -> Vec<String> {
    if !claude {
        return Vec::new();
    }
    tools.iter().filter(|t| t.starts_with("Bash(")).cloned().collect()
}

/// 0 off, 1 gortex only, 2 on, 3 limited to something else.
fn bash_state(claude: bool, tools: &[String]) -> u8 {
    let limits = bash_limits(claude, tools);
    if has(tools, &spell(claude, TOOL_BASH)) {
        2
    } else if limits.is_empty() {
        0
    } else if limits.iter().all(|t| t == TOOL_BASH_GORTEX) {
        1
    } else {
        3
    }
}

/// A plain word, such as `Read` or `bash`. A name like `mcp__files` is spelled one way only.
fn is_word(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphabetic())
}

fn capitalised(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn push_once(names: &mut Vec<String>, name: String) {
    if !names.contains(&name) {
        names.push(name);
    }
}

/// A step's tools as its new harness spells them: `Read` for Claude, `read` for Pi.
/// Pi cannot say a Bash limit, so a step limited to `rg` gets no bash in Pi, never all of it.
/// Going to Claude, `claude_bash` is what the step's Bash was before it left: its limits come
/// back, and its plain Bash comes back when bash is still on.
fn respelled(tools: &[String], to_claude: bool, claude_bash: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for tool in tools {
        // Bash is settled after the other tools.
        if is_bash(!to_claude, tool) {
            continue;
        }
        let name = match (is_word(tool), to_claude) {
            (true, true) => capitalised(tool),
            (true, false) => tool.to_lowercase(),
            (false, _) => tool.clone(),
        };
        push_once(&mut out, name);
    }
    if to_claude {
        let on = has(tools, &spell(false, TOOL_BASH));
        let back: Vec<&String> =
            claude_bash.iter().filter(|tool| on || tool.starts_with("Bash(")).collect();
        if back.is_empty() && on {
            push_once(&mut out, TOOL_BASH.to_string());
        }
        for tool in back {
            push_once(&mut out, tool.clone());
        }
    } else if has(tools, TOOL_BASH) {
        push_once(&mut out, spell(false, TOOL_BASH));
    }
    out
}

/// `Bash(rg:*)` reads `rg only`.
fn limit_text(limits: &[String]) -> String {
    let names: Vec<&str> = limits
        .iter()
        .map(|t| {
            let inner = t
                .strip_prefix("Bash(")
                .and_then(|rest| rest.strip_suffix(')'))
                .unwrap_or(t.as_str());
            inner.strip_suffix(":*").unwrap_or(inner)
        })
        .collect();
    format!("{} only", names.join(", "))
}

/// Session names the popup cycles through: those used in the file, `work`, then fresh.
fn session_choices(steps: &[Step]) -> Vec<String> {
    let mut choices = vec![SESSION.to_string()];
    for step in steps {
        if let Some(s) = literal(&step.session) {
            if !choices.iter().any(|c| c == s) {
                choices.push(s.to_string());
            }
        }
    }
    choices.push(String::new());
    choices
}

fn valid_id_char(c: char) -> bool {
    c.is_alphanumeric() || c == '-' || c == '_'
}

fn setting_text(value: &SettingValue) -> (String, bool) {
    match value {
        SettingValue::Unset => ("default".to_string(), true),
        SettingValue::Literal(s) => (s.clone(), false),
        SettingValue::Code(_) => ("code".to_string(), true),
    }
}

/// On or off for a tool, by the name the step's list holds it under.
fn flag_text(step: &Step, name: &str) -> (String, bool) {
    match &step.tools {
        None => ("\u{2014}".to_string(), true),
        Some(t) => (if has(t, name) { "on" } else { "off" }.to_string(), false),
    }
}

/// The tools a step's settings name one by one: Read and Edit, then every other tool it has.
/// Its Bash entries are one setting of their own.
fn shown_tools(step: &Step) -> Vec<String> {
    let mut names = vec![spell(step.claude, TOOL_READ), spell(step.claude, TOOL_EDIT)];
    for name in step.tools.iter().flatten() {
        if !is_bash(step.claude, name) && !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

/// The code behind a row of the popup, when code computes its value.
fn popup_code<'a>(p: &'a Popup, step: &'a Step, row: Row) -> Option<&'a str> {
    match row {
        Row::Tool(_) | Row::Bash if step.tools.is_none() => p.tools_code.as_deref(),
        _ => row_code(step, row),
    }
}

/// The value beside a row of the popup, and whether it is drawn dim.
fn popup_value(p: &Popup, step: &Step, row: Row) -> (String, bool) {
    if matches!(row, Row::Tool(_) | Row::Bash) && popup_code(p, step, row).is_some() {
        return ("code".to_string(), true);
    }
    match row {
        Row::Tool(index) => match p.tools.get(index) {
            Some(name) => flag_text(step, name),
            None => ("\u{2014}".to_string(), true),
        },
        // As the file names it, which the popup read when it opened or last changed it.
        Row::Harness if !p.harness.is_empty() => (p.harness.clone(), false),
        other => row_value(step, other),
    }
}

fn row_value(step: &Step, row: Row) -> (String, bool) {
    match row {
        Row::Model => setting_text(&step.model),
        Row::Session => match &step.session {
            // Leaving the key out is what makes a fresh session.
            SettingValue::Unset => ("fresh".to_string(), false),
            other => setting_text(other),
        },
        // A tool row is named by the popup that lists it; see `popup_value`.
        Row::Tool(_) => ("\u{2014}".to_string(), true),
        Row::Bash => match &step.tools {
            None => ("\u{2014}".to_string(), true),
            Some(t) => (
                match bash_state(step.claude, t) {
                    3 => limit_text(&bash_limits(step.claude, t)),
                    2 => "on".to_string(),
                    1 => "gortex only".to_string(),
                    _ => "off".to_string(),
                },
                false,
            ),
        },
        Row::CallLimit => setting_text(&step.call_limit),
        Row::Harness => (if step.claude { HARNESS_CLAUDE } else { HARNESS_PI }.to_string(), false),
        Row::Prompt => match &step.prompt {
            SettingValue::Code(_) => ("code".to_string(), true),
            _ => ("open".to_string(), false),
        },
    }
}

fn row_code(step: &Step, row: Row) -> Option<&str> {
    let value = match row {
        Row::Model => &step.model,
        Row::Session => &step.session,
        Row::CallLimit => &step.call_limit,
        Row::Prompt => &step.prompt,
        _ => return None,
    };
    match value {
        SettingValue::Code(expr) => Some(expr.as_str()),
        _ => None,
    }
}

impl BenchState {
    pub fn new(name: String, source: String) -> Self {
        let mut state = Self {
            name,
            source,
            steps: Vec::new(),
            problem: None,
            selected: 0,
            scroll: 0,
            mode: Mode::Steps,
            notice: None,
            select_after: None,
            harness: HashMap::new(),
            kept_limits: HashMap::new(),
            panels: Panels::new("bench", &BENCH_PANELS),
            runs: Vec::new(),
        };
        state.reparse();
        state
    }

    #[cfg(test)]
    fn stub(name: &str, steps: Vec<Step>) -> Self {
        Self {
            name: name.to_string(),
            source: String::new(),
            steps,
            problem: None,
            selected: 0,
            scroll: 0,
            mode: Mode::Steps,
            notice: None,
            select_after: None,
            harness: HashMap::new(),
            kept_limits: HashMap::new(),
            panels: Panels::new("bench", &BENCH_PANELS),
            runs: Vec::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn set_name(&mut self, name: String) {
        self.name = name;
    }

    /// Read which panels are on from `store`, and save every later change there.
    pub fn remember_panels(&mut self, store: Option<PathBuf>) {
        self.panels.remember_in(store);
    }

    /// This workflow's runs, newest first. True when they are not the ones shown before.
    pub fn set_runs(&mut self, runs: Vec<RunLine>) -> bool {
        let changed = self.runs != runs;
        self.runs = runs;
        changed
    }

    pub fn shows_runs(&self) -> bool {
        self.panels.is_on(view::PANEL_RUNS)
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// After a revert: take the old text back and read it again.
    pub fn set_source(&mut self, source: String) {
        self.select_after = self.current().map(|s| s.id.clone());
        self.source = source;
        self.reparse();
    }

    pub fn set_notice(&mut self, notice: Option<String>) {
        self.notice = notice;
    }

    /// The step list's actions for the `g` menu; None while a popup, editor or question is open.
    pub fn menu_items(&self) -> Option<Vec<MenuItem>> {
        if !matches!(self.mode, Mode::Steps) || self.panels.popup_open() {
            return None;
        }
        let ch = KeyCode::Char;
        let mut items = Vec::new();
        if !self.steps.is_empty() {
            items.push(MenuItem::action("Step settings", KeyCode::Enter));
            items.push(MenuItem::action("Run this workflow", ch('r')));
        }
        items.push(MenuItem::action("Add a step", ch('+')));
        if !self.steps.is_empty() {
            items.push(MenuItem::action("Remove this step", ch('-')));
        }
        items.push(MenuItem::action("Duplicate this workflow", ch('d')));
        items.push(MenuItem::action("Rename this workflow", ch('R')));
        items.push(MenuItem::action("Delete this workflow", ch('X')));
        items.push(MenuItem::action("Design with an agent", ch('e')));
        items.push(MenuItem::action("All runs", ch('a')));
        items.push(MenuItem::action("Sessions", ch('s')));
        items.push(MenuItem::action("Panels and theme", ch('c')));
        for (index, spec) in self.panels.specs().iter().enumerate() {
            items.push(MenuItem::toggle(spec.label, ch(spec.key), self.panels.is_on(index)));
        }
        items.push(MenuItem::action("Every key", ch('?')));
        Some(items)
    }

    /// The keys of the step list, for `?`.
    pub fn help_keys(&self) -> &'static [(&'static str, &'static str)] {
        &[
            ("j / k / ↑ / ↓", "Move through the steps"),
            ("Enter", "Step settings"),
            ("r", "Run this workflow"),
            ("+", "Add a step"),
            ("-", "Remove this step"),
            ("d", "Duplicate this workflow"),
            ("R", "Rename this workflow"),
            ("X", "Delete this workflow"),
            ("e", "Design with an agent"),
            ("a / F4", "All runs"),
            ("s", "Sessions"),
            ("1-4", "Turn a panel on or off"),
            ("c", "Panels and theme"),
            ("g", "Menu of the actions here"),
            ("?", "These keys"),
            ("Esc", "Back"),
        ]
    }

    pub fn shortcut_labels(&self) -> Vec<String> {
        if self.panels.popup_open() {
            return vec!["Space change".to_string(), "Esc close".to_string()];
        }
        let code_step =
            self.current().is_some_and(|s| s.kind == workflow_source::StepKind::Code);
        let labels: &[&str] = match &self.mode {
            Mode::Steps if self.steps.is_empty() => {
                &["+ add step", "1-4 panels", "c panels, theme", "g menu", "Esc back"]
            }
            Mode::Steps => {
                &["\u{21B5} settings", "r run", "1-4 panels", "c panels, theme", "g menu"]
            }
            Mode::Popup(_) if code_step => &["Esc back"],
            Mode::Popup(p) if p.typing.is_some() => &["digits", "\u{21B5} set", "Esc cancel"],
            Mode::Popup(p) if p.confirm => &["Space replace the code", "Esc keep it"],
            Mode::Popup(_) => &["Space change", "\u{21B5} open", "Esc back"],
            Mode::Editor(e) if e.code => &["Ctrl+S save the code", "Esc back"],
            Mode::Editor(_) => &["Ctrl+S save", "Esc back"],
            Mode::Add(_) => &["\u{21B5} add", "Esc cancel"],
            Mode::Remove => &["y yes", "Esc no"],
        };
        labels.iter().map(|s| s.to_string()).collect()
    }

    fn current(&self) -> Option<&Step> {
        self.steps.get(self.selected)
    }

    /// The tools the settings popup lists for `step`: the ones it shows, those it has been
    /// offered before, and those the other steps of the same harness use.
    fn offered_tools(&self, step: &Step) -> Vec<String> {
        let mut names = shown_tools(step);
        let kept = self.kept_limits.get(&step.id).map(|kept| kept.tools.as_slice()).unwrap_or(&[]);
        let others = self
            .steps
            .iter()
            .filter(|other| other.claude == step.claude)
            .flat_map(|other| other.tools.iter().flatten());
        for name in kept.iter().chain(others) {
            if !is_bash(step.claude, name) && !names.contains(name) {
                names.push(name.clone());
            }
        }
        names
    }

    /// Open the settings popup of the selected step on `row`; a row past the end is the last.
    fn open_settings(&mut self, row: usize) {
        let Some(step) = self.current().cloned() else {
            return;
        };
        let mut popup = Popup::at(0);
        popup.harness = self.harness_of(&step);
        if step.kind != workflow_source::StepKind::Code {
            popup.tools = self.offered_tools(&step);
            self.kept_limits.entry(step.id.clone()).or_default().tools = popup.tools.clone();
            popup.shared_tools =
                workflow_source::shared_const(&self.source, &step.id, Setting::Tools);
            popup.tools_code = workflow_source::tools_code(&self.source, &step.id);
        }
        popup.row = row.min(popup.rows().len() - 1);
        self.mode = Mode::Popup(popup);
    }

    fn reparse(&mut self) {
        match workflow_source::read_steps(&self.source) {
            Ok(steps) => {
                self.steps = steps;
                self.problem = None;
            }
            Err(e) => {
                self.steps.clear();
                self.problem = Some(e);
            }
        }
        self.harness = workflow_source::harnesses(&self.source);
        if let Some(id) = self.select_after.take() {
            if let Some(i) = self.steps.iter().position(|s| s.id == id) {
                self.selected = i;
                return;
            }
        }
        self.selected = self.selected.min(self.steps.len().saturating_sub(1));
    }

    /// Take the new text, and hand it to the pager to save.
    fn apply(&mut self, result: Result<String, String>, select: Option<String>) -> BenchOutcome {
        match result {
            Ok(text) => {
                self.select_after = select.or_else(|| self.current().map(|s| s.id.clone()));
                self.source = text;
                self.reparse();
                BenchOutcome::Save(self.source.clone())
            }
            Err(reason) => {
                self.notice = Some(reason);
                BenchOutcome::Changed
            }
        }
    }

    fn set(&mut self, id: &str, setting: Setting, value: &str, overwrite: bool) -> BenchOutcome {
        let result = workflow_source::set_setting(&self.source, id, setting, value, overwrite);
        self.apply(result, None)
    }

    fn write_tools(&mut self, id: &str, tools: Vec<String>, overwrite: bool) -> BenchOutcome {
        let result = workflow_source::set_tools_over(&self.source, id, &tools, overwrite);
        self.apply(result, None)
    }

    /// Change a step's harness and respell its tools for it, in one save, so the file never
    /// holds a Pi step with Claude's tool names. Tools that code computes are left as they are.
    fn set_harness(&mut self, step: &Step, harness: &str) -> BenchOutcome {
        let to_claude = harness == HARNESS_CLAUDE;
        let mut kept = self.kept_limits.get(&step.id).cloned().unwrap_or_default();
        let mut tools = None;
        if step.claude != to_claude {
            kept.tools = respelled(&kept.tools, to_claude, &[]);
            if let Some(old) = &step.tools {
                if !to_claude {
                    kept.claude_bash =
                        old.iter().filter(|tool| is_bash(true, tool.as_str())).cloned().collect();
                }
                tools = Some(respelled(old, to_claude, &kept.claude_bash));
            }
        }
        let result = workflow_source::set_harness(&self.source, &step.id, harness).and_then(
            |text| match &tools {
                Some(tools) => workflow_source::set_tools_over(&text, &step.id, tools, false),
                None => Ok(text),
            },
        );
        if result.is_ok() {
            self.kept_limits.insert(step.id.clone(), kept);
        }
        self.apply(result, None)
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> BenchOutcome {
        if key.kind == KeyEventKind::Release {
            return BenchOutcome::Unchanged;
        }
        self.notice = None;
        if self.panels.popup_open() {
            let outcome = self.panels.handle_key(key);
            return self.after_panels(outcome);
        }
        let mode = std::mem::replace(&mut self.mode, Mode::Steps);
        match mode {
            Mode::Steps => self.steps_key(key),
            Mode::Popup(p) => self.popup_key(p, key),
            Mode::Editor(e) => self.editor_key(e, key),
            Mode::Add(text) => self.add_key(text, key),
            Mode::Remove => self.remove_key(key),
        }
    }

    pub fn handle_paste(&mut self, text: &str) -> BenchOutcome {
        match &mut self.mode {
            Mode::Editor(e) => {
                e.insert_text(text);
                BenchOutcome::Changed
            }
            Mode::Add(t) => {
                t.extend(text.chars().filter(|c| valid_id_char(*c)));
                BenchOutcome::Changed
            }
            Mode::Popup(p) if p.typing.is_some() => {
                if let Some(t) = p.typing.as_mut() {
                    t.extend(text.chars().filter(|c| c.is_ascii_digit()));
                }
                BenchOutcome::Changed
            }
            _ => BenchOutcome::Unchanged,
        }
    }

    fn after_panels(&mut self, outcome: PanelsKey) -> BenchOutcome {
        if let Some(error) = self.panels.take_error() {
            self.notice = Some(error);
        }
        match outcome {
            PanelsKey::Unhandled => BenchOutcome::Unchanged,
            PanelsKey::Changed | PanelsKey::Toggled(_) => BenchOutcome::Changed,
            PanelsKey::Theme(name) => BenchOutcome::Theme(name),
        }
    }

    fn steps_key(&mut self, key: &KeyEvent) -> BenchOutcome {
        let plain = is_plain(key);
        // A number key switches its panel and `c` opens the panel popup.
        let switched = self.panels.handle_key(key);
        if switched != PanelsKey::Unhandled {
            return self.after_panels(switched);
        }
        match key.code {
            KeyCode::Esc => BenchOutcome::Close,
            KeyCode::Down | KeyCode::Char('j') if plain => {
                if self.selected + 1 < self.steps.len() {
                    self.selected += 1;
                    BenchOutcome::Changed
                } else {
                    BenchOutcome::Unchanged
                }
            }
            KeyCode::Up | KeyCode::Char('k') if plain => {
                if self.selected > 0 {
                    self.selected -= 1;
                    BenchOutcome::Changed
                } else {
                    BenchOutcome::Unchanged
                }
            }
            KeyCode::Home | KeyCode::Char('g') if plain => {
                self.selected = 0;
                BenchOutcome::Changed
            }
            KeyCode::End | KeyCode::Char('G') if plain => {
                self.selected = self.steps.len().saturating_sub(1);
                BenchOutcome::Changed
            }
            KeyCode::Enter if !self.steps.is_empty() => {
                self.open_settings(0);
                BenchOutcome::Changed
            }
            KeyCode::Char('+') if plain => {
                self.mode = Mode::Add(String::new());
                BenchOutcome::Changed
            }
            KeyCode::Char('-') if plain && !self.steps.is_empty() => {
                self.mode = Mode::Remove;
                BenchOutcome::Changed
            }
            KeyCode::Char('r') if plain && !self.steps.is_empty() => BenchOutcome::Run,
            // The same letters as on Home.
            KeyCode::Char('d') if plain => BenchOutcome::Duplicate,
            KeyCode::Char('a') if plain => BenchOutcome::AllRuns,
            KeyCode::Char('s') if plain => BenchOutcome::Sessions,
            KeyCode::Char('X') if plain => BenchOutcome::Delete,
            KeyCode::Char('R') if plain => BenchOutcome::Rename,
            KeyCode::Char('e') if plain => BenchOutcome::Design,
            _ => BenchOutcome::Unchanged,
        }
    }

    fn popup_key(&mut self, mut p: Popup, key: &KeyEvent) -> BenchOutcome {
        let plain = is_plain(key);
        if self.current().is_some_and(|step| step.kind == workflow_source::StepKind::Code) {
            // A code step has no settings: Esc, Enter and Space all leave the popup.
            if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char(' ')) {
                return BenchOutcome::Changed;
            }
            self.mode = Mode::Popup(p);
            return BenchOutcome::Unchanged;
        }
        let rows = p.rows();
        let on_limit = rows.get(p.row) == Some(&Row::CallLimit);
        // What was said about the last change goes with the next key.
        p.error = None;
        let outcome = match key.code {
            KeyCode::Esc => {
                if p.typing.is_some() || p.confirm {
                    p.typing = None;
                    p.confirm = false;
                } else {
                    return BenchOutcome::Changed;
                }
                BenchOutcome::Changed
            }
            KeyCode::Down | KeyCode::Char('j') if plain && p.typing.is_none() => {
                p.row = (p.row + 1).min(rows.len() - 1);
                p.confirm = false;
                BenchOutcome::Changed
            }
            KeyCode::Up | KeyCode::Char('k') if plain && p.typing.is_none() => {
                p.row = p.row.saturating_sub(1);
                p.confirm = false;
                BenchOutcome::Changed
            }
            KeyCode::Home if p.typing.is_none() => {
                p.row = 0;
                p.confirm = false;
                BenchOutcome::Changed
            }
            KeyCode::End if p.typing.is_none() => {
                p.row = rows.len() - 1;
                p.confirm = false;
                BenchOutcome::Changed
            }
            KeyCode::Char(c) if plain && c.is_ascii_digit() && on_limit => {
                p.typing.get_or_insert_with(String::new).push(c);
                p.confirm = false;
                BenchOutcome::Changed
            }
            KeyCode::Backspace if p.typing.is_some() => {
                if let Some(t) = p.typing.as_mut() {
                    t.pop();
                }
                BenchOutcome::Changed
            }
            KeyCode::Enter | KeyCode::Char(' ') => return self.popup_act(p),
            _ => BenchOutcome::Unchanged,
        };
        self.mode = Mode::Popup(p);
        outcome
    }

    fn popup_act(&mut self, mut p: Popup) -> BenchOutcome {
        let Some(step) = self.current().cloned() else {
            return BenchOutcome::Changed;
        };
        let rows = p.rows();
        let row = rows[p.row.min(rows.len() - 1)];
        if row == Row::Prompt {
            let editor = match &step.prompt {
                SettingValue::Literal(t) => Editor::new(&step.id, t, false),
                SettingValue::Unset => Editor::new(&step.id, "", false),
                // The words of a code prompt are in the function it calls, when the file has
                // it; else the expression itself is what there is to edit.
                SettingValue::Code(e) => match workflow_source::prompt_function(&self.source, e) {
                    Some((name, text)) => {
                        let mut editor = Editor::new(&step.id, &text, true);
                        editor.function = Some(name);
                        editor
                    }
                    None => Editor::new(&step.id, e, true),
                },
            };
            self.mode = Mode::Editor(editor);
            return BenchOutcome::Changed;
        }
        let is_code = popup_code(&p, &step, row).is_some();
        let typed = p.typing.take();
        if is_code && typed.is_none() && !p.confirm {
            p.confirm = true;
            self.mode = Mode::Popup(p);
            return BenchOutcome::Changed;
        }
        p.confirm = false;
        let overwrite = is_code;
        let id = step.id.clone();
        let outcome = match row {
            Row::Model => {
                let next = next_choice(&MODELS, literal(&step.model));
                self.set(&id, Setting::Model, &next, overwrite)
            }
            Row::Session => {
                let next = next_choice(&session_choices(&self.steps), literal(&step.session));
                self.set(&id, Setting::Session, &next, overwrite)
            }
            Row::CallLimit => {
                let value = match typed {
                    Some(t) => typed_limit(&t),
                    None => stepped_limit(&step.call_limit),
                };
                self.set(&id, Setting::CallLimit, &value, overwrite)
            }
            Row::Tool(index) => {
                let Some(name) = p.tools.get(index).cloned() else {
                    self.mode = Mode::Popup(p);
                    return BenchOutcome::Unchanged;
                };
                // Every other tool of the step stays as it is. Tools that came from a shared
                // list are written as this step's own list.
                let mut tools = step.tools.clone().unwrap_or_default();
                if has(&tools, &name) {
                    tools.retain(|t| *t != name);
                } else {
                    tools.push(name);
                }
                self.write_tools(&id, tools, overwrite)
            }
            Row::Bash => {
                let claude = step.claude;
                let mut tools = step.tools.clone().unwrap_or_default();
                // off -> the limit it had, else gortex only -> on -> off;
                // a Pi step only has off and on.
                let state = bash_state(claude, &tools);
                if state == 3 {
                    self.kept_limits.entry(id.clone()).or_default().limits =
                        bash_limits(claude, &tools);
                }
                let kept =
                    self.kept_limits.get(&id).map(|kept| kept.limits.clone()).unwrap_or_default();
                let next = match state {
                    0 if claude && !kept.is_empty() => 3,
                    0 if claude => 1,
                    1 if !kept.is_empty() => 3,
                    0 | 1 | 3 => 2,
                    _ => 0,
                };
                tools.retain(|t| !is_bash(claude, t));
                match next {
                    1 => tools.push(TOOL_BASH_GORTEX.to_string()),
                    2 => tools.push(spell(claude, TOOL_BASH)),
                    3 => tools.extend(kept),
                    _ => {}
                }
                self.write_tools(&id, tools, overwrite)
            }
            Row::Harness => {
                let next = next_choice(&HARNESSES, Some(self.harness_of(&step).as_str()));
                self.set_harness(&step, &next)
            }
            Row::Prompt => BenchOutcome::Changed,
        };
        // A change that was refused is said in the popup, where it wraps.
        if !matches!(outcome, BenchOutcome::Save(_)) {
            p.error = self.notice.take();
        }
        // Tools that were written are this step's own list now.
        p.shared_tools = workflow_source::shared_const(&self.source, &id, Setting::Tools);
        p.tools_code = workflow_source::tools_code(&self.source, &id);
        // A new harness spells the tools its own way: list them again, and stay on Harness.
        if row == Row::Harness
            && let Some(now) = self.current().cloned()
        {
            p.harness = self.harness_of(&now);
            p.tools = self.offered_tools(&now);
            self.kept_limits.entry(id.clone()).or_default().tools = p.tools.clone();
            p.row = p.rows().iter().position(|r| *r == Row::Harness).unwrap_or(p.row);
        }
        self.mode = Mode::Popup(p);
        outcome
    }

    fn editor_key(&mut self, mut e: Editor, key: &KeyEvent) -> BenchOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // Back to the settings, on Prompt: their last row.
        let back = |state: &mut Self| state.open_settings(usize::MAX);
        match key.code {
            KeyCode::Esc => {
                back(self);
                return BenchOutcome::Changed;
            }
            KeyCode::Char('s') if ctrl => {
                let text = e.text();
                if text == e.original {
                    back(self);
                    return BenchOutcome::Changed;
                }
                let id = e.step.clone();
                // Code is written back as code; only a plain-text prompt is written as text.
                let outcome = if let Some(name) = &e.function {
                    let result = workflow_source::set_function(&self.source, name, &text);
                    self.apply(result, None)
                } else if e.code {
                    let result = workflow_source::set_prompt_code(&self.source, &id, &text);
                    self.apply(result, None)
                } else {
                    self.set(&id, Setting::Prompt, &text, false)
                };
                if matches!(outcome, BenchOutcome::Save(_)) {
                    back(self);
                } else {
                    self.mode = Mode::Editor(e);
                }
                return outcome;
            }
            KeyCode::Up => e.up(),
            KeyCode::Down => e.down(),
            KeyCode::Left => e.left(),
            KeyCode::Right => e.right(),
            KeyCode::Home => e.col = 0,
            KeyCode::End => e.col = e.line_len(e.row),
            KeyCode::Enter => e.newline(),
            KeyCode::Backspace => e.backspace(),
            KeyCode::Delete => e.delete(),
            KeyCode::Tab => e.insert_text("  "),
            KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                e.insert_char(c)
            }
            _ => {
                self.mode = Mode::Editor(e);
                return BenchOutcome::Unchanged;
            }
        }
        self.mode = Mode::Editor(e);
        BenchOutcome::Changed
    }

    fn add_key(&mut self, mut text: String, key: &KeyEvent) -> BenchOutcome {
        match key.code {
            KeyCode::Esc => BenchOutcome::Changed,
            KeyCode::Enter => {
                let id = text.trim().to_string();
                if id.is_empty() {
                    self.mode = Mode::Add(text);
                    return BenchOutcome::Unchanged;
                }
                if self.steps.iter().any(|s| s.id == id) {
                    self.notice = Some(format!("{id} is already a step"));
                    self.mode = Mode::Add(text);
                    return BenchOutcome::Changed;
                }
                let after = self.current().map(|s| s.id.clone());
                let result = workflow_source::add_agent_step(&self.source, after.as_deref(), &id);
                self.apply(result, Some(id))
            }
            KeyCode::Backspace => {
                text.pop();
                self.mode = Mode::Add(text);
                BenchOutcome::Changed
            }
            KeyCode::Char(c) if is_plain(key) => {
                let c = if c == ' ' { '-' } else { c };
                if valid_id_char(c) {
                    text.push(c);
                }
                self.mode = Mode::Add(text);
                BenchOutcome::Changed
            }
            _ => {
                self.mode = Mode::Add(text);
                BenchOutcome::Unchanged
            }
        }
    }

    fn remove_key(&mut self, key: &KeyEvent) -> BenchOutcome {
        match key.code {
            KeyCode::Char('y') | KeyCode::Enter => {
                let Some(id) = self.current().map(|s| s.id.clone()) else {
                    return BenchOutcome::Changed;
                };
                let result = workflow_source::remove_step(&self.source, &id);
                self.apply(result, None)
            }
            KeyCode::Esc | KeyCode::Char('n') => BenchOutcome::Changed,
            _ => {
                self.mode = Mode::Remove;
                BenchOutcome::Unchanged
            }
        }
    }

    pub fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        if area.width < 8 || area.height < 3 {
            return;
        }
        let base = Style::reset().bg(theme.bg_base).fg(theme.text_primary);
        for y in area.y..area.y + area.height {
            buf.set_string(area.x, y, " ".repeat(area.width as usize), base);
        }
        if let Mode::Editor(e) = &mut self.mode {
            render_editor(buf, area, e, theme, self.notice.as_deref());
            return;
        }

        let x = area.x + 1;
        let w = area.width.saturating_sub(2);
        // The last rows are for a notice, which wraps, or a question.
        let notice_lines: Vec<String> = match self.notice.as_deref() {
            Some(notice) => {
                let mut lines = view::wrap(notice, usize::from(w).max(1));
                if lines.len() > NOTICE_ROWS {
                    lines.truncate(NOTICE_ROWS);
                    if let Some(last) = lines.last_mut() {
                        last.push('\u{2026}');
                    }
                }
                lines
            }
            None => Vec::new(),
        };
        let footer_rows = (notice_lines.len() as u16).clamp(1, area.height - 2);
        let body = Rect::new(area.x, area.y, area.width, area.height - footer_rows);
        self.render_panels(buf, body, theme);

        if let (Mode::Popup(p), Some(step)) = (&self.mode, self.steps.get(self.selected)) {
            render_popup(buf, body, p, step, theme);
        }
        self.panels.render_popup(buf, body, theme);

        let footer_y = area.y + area.height - 1;
        if !notice_lines.is_empty() {
            let first = area.y + area.height - footer_rows;
            for (offset, line) in notice_lines.iter().take(usize::from(footer_rows)).enumerate() {
                put(buf, x, first + offset as u16, w, line, Style::default().fg(theme.warning));
            }
            return;
        }
        // The key hints are drawn once, in the modal footer (`shortcut_labels`).
        match &self.mode {
            Mode::Add(text) => {
                let line = format!("new step id: {text}{CURSOR}");
                put(buf, x, footer_y, w, &line, Style::default().fg(theme.text_primary));
            }
            Mode::Remove => {
                let id = self.steps.get(self.selected).map_or("", |s| s.id.as_str());
                let line = format!("remove {id}?");
                put(buf, x, footer_y, w, &line, Style::default().fg(theme.warning));
            }
            Mode::Steps | Mode::Popup(_) | Mode::Editor(_) => {}
        }
    }
}

fn put(buf: &mut Buffer, x: u16, y: u16, width: u16, text: &str, style: Style) {
    if width == 0 {
        return;
    }
    buf.set_stringn(x, y, text, width as usize, style);
}

/// What the popup says under its rows about the selected one, wrapped to `width`: the code
/// behind it, where its tools come from, the question before code is replaced, and why a change
/// was refused. The keys are in the modal footer (`shortcut_labels`), never here.
fn popup_notes(
    p: &Popup,
    step: &Step,
    row: Row,
    width: usize,
    theme: &Theme,
) -> Vec<(String, Style)> {
    let dim = Style::default().fg(theme.gray);
    let warning = Style::default().fg(theme.warning);
    let mut notes: Vec<(String, Style)> = Vec::new();
    let mut say = |text: &str, style: Style| {
        let mut lines = view::wrap(text, width);
        if lines.len() > POPUP_NOTE_MAX {
            lines.truncate(POPUP_NOTE_MAX);
            if let Some(last) = lines.last_mut() {
                last.push('\u{2026}');
            }
        }
        notes.extend(lines.into_iter().map(|line| (line, style)));
    };
    match popup_code(p, step, row) {
        Some(_) if row == Row::Prompt => {
            say("This prompt is built by code. Enter opens that code for editing.", dim);
        }
        Some(code) => {
            let flat = code.split_whitespace().collect::<Vec<_>>().join(" ");
            say(&format!("This value is computed by code: {flat}"), dim);
        }
        None => {
            if let (Row::Tool(_) | Row::Bash, Some(name)) = (row, p.shared_tools.as_deref()) {
                let text = format!(
                    "These tools come from {name}, which other steps can share. A change is written for this step only."
                );
                say(&text, dim);
            }
        }
    }
    if p.confirm {
        say("Replace the code with a value?", warning);
    }
    if let Some(error) = p.error.as_deref() {
        say(error, warning);
    }
    notes
}

fn render_popup(buf: &mut Buffer, area: Rect, p: &Popup, step: &Step, theme: &Theme) {
    let theme = &theme.solid();
    let chars = |text: &str| text.chars().count();
    let code_step = step.kind == workflow_source::StepKind::Code;
    let rows = if code_step { Vec::new() } else { p.rows() };
    let cursor = p.row.min(rows.len().saturating_sub(1));
    let values: Vec<(String, bool)> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| match (&p.typing, index == cursor) {
            (Some(typed), true) => (format!("{typed}{CURSOR}"), false),
            _ => popup_value(p, step, *row),
        })
        .collect();
    let label_w = rows
        .iter()
        .map(|row| chars(p.label(*row)) + 2)
        .max()
        .unwrap_or(0)
        .max(usize::from(LABEL_W));
    let value_w = values.iter().map(|(value, _)| chars(value)).max().unwrap_or(0);
    // Border, marker, name, value, a space and the border.
    let wanted = u16::try_from(label_w + value_w + 6).unwrap_or(u16::MAX).max(POPUP_W);
    let w = area.width.saturating_sub(2).min(wanted);
    if w < 20 || area.height < 6 {
        return;
    }
    let text_w = usize::from(w - 4);
    let notes: Vec<(String, Style)> = if code_step {
        let text = Style::default().fg(theme.text_primary);
        let dim = Style::default().fg(theme.gray);
        let mut lines: Vec<(String, Style)> = Vec::new();
        lines.extend(view::wrap("Runs code, not an agent.", text_w).into_iter().map(|l| (l, text)));
        lines.extend(
            view::wrap("Change it in the workflow file.", text_w).into_iter().map(|l| (l, dim)),
        );
        lines
    } else {
        popup_notes(p, step, rows[cursor], text_w, theme)
    };
    // The top border, the rows, then (only when there is one) a gap and what is said about the
    // selected row, the bottom border: the popup is as tall as what it holds.
    let gap_for = |note_h: usize| usize::from(note_h > 0 && !rows.is_empty());
    let wanted_h = u16::try_from(rows.len() + notes.len() + gap_for(notes.len()) + 2).unwrap_or(u16::MAX);
    let h = wanted_h.min(area.height);
    let inside = usize::from(h - 2);
    // In a short window the notes give way before the rows do.
    let note_h = if rows.is_empty() { notes.len().min(inside) } else { notes.len().min(inside.saturating_sub(2)) };
    let gap = gap_for(note_h);
    let visible = (inside - note_h - gap).min(rows.len());

    let px = area.x + (area.width - w) / 2;
    let py = area.y + (area.height - h) / 2;
    let clear = Style::reset().bg(theme.bg_base).fg(theme.text_primary);
    let border = Style::default().fg(theme.selection_border);
    let inner_w = (w - 2) as usize;
    for y in py..py + h {
        buf.set_string(px, y, " ".repeat(w as usize), clear);
    }
    let title = if p.harness.is_empty() || code_step {
        format!(" {} ", step.id)
    } else {
        format!(" {} \u{b7} {} ", step.id, p.harness)
    };
    let title: String = title.chars().take(inner_w).collect();
    let title_w = title.chars().count();
    let left = (inner_w - title_w) / 2;
    let top = format!(
        "\u{256D}{}{}{}\u{256E}",
        "\u{2500}".repeat(left),
        title,
        "\u{2500}".repeat(inner_w - left - title_w)
    );
    buf.set_string(px, py, top, border);
    for y in py + 1..py + h - 1 {
        buf.set_string(px, y, "\u{2502}", border);
        buf.set_string(px + w - 1, y, "\u{2502}", border);
    }
    buf.set_string(
        px,
        py + h - 1,
        format!("\u{2570}{}\u{256F}", "\u{2500}".repeat(inner_w)),
        border,
    );

    // In a narrow window the value keeps its room before a long tool name does.
    let label_w = label_w.min(usize::from(w) - 10) as u16;
    let value_x = px + 4 + label_w;
    let value_w = (px + w - 2).saturating_sub(value_x);
    let first = (cursor + 1).saturating_sub(visible);
    for (offset, index) in (first..rows.len()).take(visible).enumerate() {
        let y = py + 1 + offset as u16;
        let selected = index == cursor;
        if selected {
            put(buf, px + 2, y, 1, MARKER, Style::default().fg(theme.accent_assistant));
        }
        let label_style = if selected {
            Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_secondary)
        };
        put(buf, px + 4, y, label_w.saturating_sub(1), p.label(rows[index]), label_style);
        let (text, dim) = &values[index];
        let color = match text.as_str() {
            _ if *dim => theme.gray,
            "on" => theme.accent_assistant,
            "off" => theme.gray,
            _ => theme.text_primary,
        };
        put(buf, value_x, y, value_w, text, Style::default().fg(color));
    }
    if visible > 0 && rows.len() > visible {
        let more = format!(" {}-{} of {} ", first + 1, first + visible, rows.len());
        let more_w = chars(&more) as u16;
        if more_w + 2 <= w - 2 {
            let at = px + w - 2 - more_w;
            put(buf, at, py + h - 1, more_w, &more, Style::default().fg(theme.gray));
        }
    }
    let notes_y = py + 1 + (visible + gap) as u16;
    for (offset, (text, style)) in notes.iter().take(note_h).enumerate() {
        put(buf, px + 2, notes_y + offset as u16, w - 4, text, *style);
    }
}

fn render_editor(buf: &mut Buffer, area: Rect, e: &mut Editor, theme: &Theme, notice: Option<&str>) {
    let x = area.x + 1;
    let w = area.width.saturating_sub(2);
    let title = match (&e.function, e.code) {
        (Some(name), _) => format!(
            "{} \u{00B7} prompt \u{00B7} built by function {name}, shown here",
            e.step
        ),
        (None, true) => format!("{} \u{00B7} prompt \u{00B7} built by this code", e.step),
        (None, false) => format!("{} \u{00B7} prompt", e.step),
    };
    put(
        buf,
        x,
        area.y,
        w,
        &title,
        Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD),
    );
    let view_h = (area.height as usize).saturating_sub(4);
    if view_h > 0 {
        // Long lines wrap at the edge; `top` counts wrapped rows.
        let cols = usize::from(w).max(1);
        let mut visual: Vec<(usize, usize, String)> = Vec::new();
        let mut cursor_row = 0;
        for (i, line) in e.lines.iter().enumerate() {
            let chars: Vec<char> = line.chars().collect();
            for k in 0..=chars.len() / cols {
                if i == e.row && k == e.col / cols {
                    cursor_row = visual.len();
                }
                let from = k * cols;
                let to = (from + cols).min(chars.len());
                visual.push((i, from, chars[from.min(to)..to].iter().collect()));
            }
        }
        if cursor_row < e.top {
            e.top = cursor_row;
        }
        if cursor_row >= e.top + view_h {
            e.top = cursor_row + 1 - view_h;
        }
        let text_style = Style::default().fg(theme.text_primary);
        for (n, (_, _, shown)) in visual.iter().enumerate().skip(e.top).take(view_h) {
            let y = area.y + 2 + (n - e.top) as u16;
            put(buf, x, y, w, shown, text_style);
            if n == cursor_row {
                let at = e.col % cols;
                let ch = shown.chars().nth(at).unwrap_or(' ');
                buf.set_string(
                    x + at as u16,
                    y,
                    ch.to_string(),
                    text_style.add_modifier(Modifier::REVERSED),
                );
            }
        }
    }
    let footer_y = area.y + area.height - 1;
    if let Some(n) = notice {
        put(buf, x, footer_y, w, n, Style::default().fg(theme.warning));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn agent(id: &str) -> Step {
        Step {
            id: id.to_string(),
            kind: workflow_source::StepKind::Agent,
            claude: true,
            model: SettingValue::Unset,
            session: SettingValue::Unset,
            tools: None,
            call_limit: SettingValue::Unset,
            prompt: SettingValue::Unset,
        }
    }

    fn scout() -> Step {
        Step {
            model: SettingValue::Literal("sonnet".into()),
            session: SettingValue::Literal("work".into()),
            tools: Some(vec![TOOL_READ.into(), TOOL_BASH_GORTEX.into()]),
            call_limit: SettingValue::Literal("15".into()),
            prompt: SettingValue::Literal("Find the code.".into()),
            ..agent("scout")
        }
    }

    fn message_viewer_return() -> BenchState {
        let mut steps = vec![scout()];
        for id in ["build", "apply", "integrate", "verify", "review", "decide", "land"] {
            steps.push(agent(id));
        }
        BenchState::stub("message-viewer-return", steps)
    }

    fn draw(state: &mut BenchState, width: u16) -> String {
        let area = Rect::new(0, 0, width, 24);
        let mut buf = Buffer::empty(area);
        state.render(&mut buf, area, &Theme::current());
        let mut out = String::new();
        for y in 0..area.height {
            for x in 0..area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    /// A real workflow text, built only through the source model's own writers.
    fn real_source(ids: &[&str]) -> String {
        let mut text = workflow_source::empty_workflow("demo");
        let mut last: Option<String> = None;
        for id in ids {
            text = workflow_source::add_step(&text, last.as_deref(), id).expect("add step");
            last = Some((*id).to_string());
        }
        text
    }

    #[test]
    fn call_limit_steps_by_five() {
        assert_eq!(stepped_limit(&SettingValue::Unset), "5");
        assert_eq!(stepped_limit(&SettingValue::Literal("15".into())), "20");
        assert_eq!(stepped_limit(&SettingValue::Literal("100".into())), "");
        assert_eq!(typed_limit("0"), "");
        assert_eq!(typed_limit("42"), "42");
    }

    fn ids(state: &BenchState) -> Vec<&str> {
        state.steps.iter().map(|step| step.id.as_str()).collect()
    }

    #[test]
    fn a_workflow_shows_its_steps_prompt_and_settings_without_a_key() {
        for width in [80, 100] {
            let mut state = message_viewer_return();
            let text = draw(&mut state, width);
            for part in [
                "Steps \u{00B7} message-viewer-return",
                "scout",
                "build",
                "Prompt \u{00B7} scout",
                "Find the code.",
                "Step settings \u{00B7} scout",
                "Model",
                "sonnet",
                "Harness",
                "claude",
                "Session",
                "work",
                "Read",
                "gortex only",
                "Call limit",
                "15",
            ] {
                assert!(text.contains(part), "width {width}: no {part:?} in\n{text}");
            }
            // The keys are in the modal footer, never in the screen.
            assert!(!text.contains("Esc back"), "{text}");
            assert!(!text.contains("Space change"), "{text}");
            assert!(!text.contains("Recent runs"), "{text}");
        }
    }

    #[test]
    fn number_keys_switch_the_panels_and_c_opens_the_popup() {
        let mut state = message_viewer_return();
        state.handle_key(&key(KeyCode::Char('2')));
        let text = draw(&mut state, 80);
        assert!(!text.contains("Prompt \u{00B7} scout"), "{text}");
        assert!(text.contains("Step settings \u{00B7} scout"), "{text}");

        state.handle_key(&key(KeyCode::Char('4')));
        let text = draw(&mut state, 80);
        assert!(text.contains("Recent runs"), "{text}");
        assert!(text.contains("Never run."), "{text}");

        state.handle_key(&key(KeyCode::Char('c')));
        let text = draw(&mut state, 80);
        assert!(text.contains("Panels"), "{text}");
        assert!(text.contains("Recent runs (4)"), "{text}");
        assert_eq!(state.shortcut_labels(), ["Space change", "Esc close"]);
        assert!(state.menu_items().is_none());
        assert!(matches!(state.handle_key(&key(KeyCode::Enter)), BenchOutcome::Theme(_)));
        // Esc closes the popup, not the screen.
        assert_eq!(state.handle_key(&key(KeyCode::Esc)), BenchOutcome::Changed);
        assert_eq!(state.handle_key(&key(KeyCode::Esc)), BenchOutcome::Close);
    }

    #[test]
    fn the_settings_popup_draws_no_keys_of_its_own() {
        let mut state = message_viewer_return();
        state.handle_key(&key(KeyCode::Enter));
        let text = draw(&mut state, 80);
        assert!(text.contains("Call limit"), "{text}");
        assert!(!text.contains("Esc back"), "{text}");
        assert!(!text.contains("Space change"), "{text}");
        assert_eq!(state.shortcut_labels(), ["Space change", "\u{21B5} open", "Esc back"]);
        for _ in 0..5 {
            state.handle_key(&key(KeyCode::Down));
        }
        state.handle_key(&key(KeyCode::Char('4')));
        assert_eq!(state.shortcut_labels(), ["digits", "\u{21B5} set", "Esc cancel"]);
    }

    #[test]
    fn cycling_bash_comes_back_to_the_limit_it_had() {
        let tools = vec!["Read".to_string(), "Bash(rg:*)".to_string()];
        let text = workflow_source::set_tools(&real_source(&["scout"]), "scout", &tools)
            .expect("set tools");
        let mut state = BenchState::new("demo".to_string(), text);
        assert_eq!(row_value(state.current().unwrap(), Row::Bash).0, "rg only");
        state.handle_key(&key(KeyCode::Enter));
        for _ in 0..4 {
            state.handle_key(&key(KeyCode::Down));
        }
        let mut seen = Vec::new();
        for _ in 0..3 {
            let outcome = state.handle_key(&key(KeyCode::Char(' ')));
            assert!(matches!(outcome, BenchOutcome::Save(_)), "{outcome:?}");
            seen.push(row_value(state.current().unwrap(), Row::Bash).0);
        }
        assert_eq!(seen, ["on", "off", "rg only"]);
        assert_eq!(state.current().unwrap().tools, Some(tools));
        assert!(state.source().contains("\"Bash(rg:*)\""), "{}", state.source());
    }

    #[test]
    fn the_harness_changes_in_the_settings_and_the_tools_are_respelled_with_it() {
        let tools = vec!["Read".to_string(), "Edit".to_string(), "Bash(rg:*)".to_string()];
        let text = workflow_source::set_tools(&real_source(&["scout"]), "scout", &tools)
            .expect("set tools");
        let mut state = BenchState::new("demo".to_string(), text);
        assert!(state.current().unwrap().claude);
        state.handle_key(&key(KeyCode::Enter));
        // Harness is the row above Prompt, the last one.
        state.handle_key(&key(KeyCode::End));
        state.handle_key(&key(KeyCode::Up));
        let drawn = draw(&mut state, 80);
        assert!(drawn.contains("scout \u{b7} claude"), "{drawn}");

        let outcome = state.handle_key(&key(KeyCode::Char(' ')));
        assert!(matches!(outcome, BenchOutcome::Save(_)), "{outcome:?}");
        let step = state.current().unwrap().clone();
        assert!(!step.claude, "{}", state.source());
        assert_eq!(state.harness_of(&step), "pi");
        // Pi cannot say `rg only`, so the step has no bash there.
        assert_eq!(step.tools, Some(vec!["read".to_string(), "edit".to_string()]));
        let drawn = draw(&mut state, 80);
        assert!(drawn.contains("scout \u{b7} pi"), "{drawn}");

        // The same row, pressed again, comes back to Claude and the limit it had.
        let outcome = state.handle_key(&key(KeyCode::Char(' ')));
        assert!(matches!(outcome, BenchOutcome::Save(_)), "{outcome:?}");
        let step = state.current().unwrap().clone();
        assert!(step.claude, "{}", state.source());
        assert_eq!(state.harness_of(&step), "claude");
        assert_eq!(step.tools, Some(tools));
        assert_eq!(row_value(&step, Row::Bash).0, "rg only");
    }

    #[test]
    fn a_bash_limit_is_not_widened_by_a_harness_that_cannot_say_it() {
        let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(respelled(&list(&["Read", "Bash"]), false, &[]), list(&["read", "bash"]));
        assert_eq!(
            respelled(&list(&["Read", "Bash(rg:*)", "mcp__files"]), false, &[]),
            list(&["read", "mcp__files"])
        );
        assert_eq!(respelled(&list(&["read", "bash"]), true, &[]), list(&["Read", "Bash"]));
        assert_eq!(
            respelled(&list(&["read"]), true, &list(&["Bash(rg:*)"])),
            list(&["Read", "Bash(rg:*)"])
        );
        // Bash that was turned off in Pi does not come back on.
        assert_eq!(respelled(&list(&["read"]), true, &list(&["Bash"])), list(&["Read"]));
    }

    /// A one-step workflow whose prompt is `code`, with the prompt editor open on it.
    fn code_prompt_editor(code: &str, rest: &str) -> BenchState {
        let with = format!("prompt: {code}");
        let mut text = real_source(&["scout"])
            .replace("prompt: () => \"Describe what this step should do.\"", &with)
            .replace("prompt: \"Describe what this step should do.\"", &with);
        text.push_str(rest);
        let mut state = BenchState::new("demo".to_string(), text);
        assert!(matches!(state.current().unwrap().prompt, SettingValue::Code(_)));
        state.handle_key(&key(KeyCode::Enter));
        // Prompt is the last row of the settings.
        state.handle_key(&key(KeyCode::End));
        state.handle_key(&key(KeyCode::Enter));
        assert_eq!(state.shortcut_labels(), ["Ctrl+S save the code", "Esc back"]);
        state
    }

    fn ctrl_s(state: &mut BenchState) -> String {
        match state.handle_key(&KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)) {
            BenchOutcome::Save(text) => text,
            other => panic!("expected a save, got {other:?}"),
        }
    }

    #[test]
    fn a_prompt_built_by_code_is_edited_and_saved_as_code() {
        let mut state = code_prompt_editor("buildPrompt(SCOUT)", "");
        match &state.mode {
            Mode::Editor(e) => assert_eq!(e.text(), "buildPrompt(SCOUT)"),
            _ => panic!("the editor is open"),
        }
        state.handle_paste("() => ");
        let saved = ctrl_s(&mut state);
        // The code stays code: never a string, which pi-workflows refuses as a prompt.
        assert!(saved.contains("prompt: () => buildPrompt(SCOUT)"), "{saved}");
        assert!(!saved.contains("prompt: \""), "{saved}");
        assert!(matches!(state.current().unwrap().prompt, SettingValue::Code(_)));
        assert_eq!(workflow_source::read_steps(&saved).unwrap().len(), 1);
    }

    #[test]
    fn a_prompt_built_by_a_function_opens_that_function_and_saves_it() {
        let function =
            "\nfunction scoutPrompt(ctx: unknown, strict: boolean): string {\n  return `Find the code. ${strict}`;\n}\n";
        let mut state = code_prompt_editor("(ctx) => scoutPrompt(ctx, false)", function);
        match &state.mode {
            Mode::Editor(e) => {
                assert!(e.text().starts_with("function scoutPrompt("), "{}", e.text());
                assert!(e.text().contains("Find the code."), "{}", e.text());
            }
            _ => panic!("the editor is open"),
        }
        state.handle_key(&key(KeyCode::Down));
        state.handle_paste("/* zz */ ");
        let saved = ctrl_s(&mut state);
        assert!(saved.contains("/* zz */"), "{saved}");
        assert!(saved.contains("prompt: (ctx) => scoutPrompt(ctx, false)"), "{saved}");
        assert!(saved.contains("Find the code."), "{saved}");
        assert!(matches!(state.current().unwrap().prompt, SettingValue::Code(_)));
        assert_eq!(workflow_source::read_steps(&saved).unwrap().len(), 1);
    }

    #[test]
    fn a_plain_prompt_is_saved_as_a_function_that_returns_the_text() {
        let mut state = BenchState::new("demo".to_string(), real_source(&["scout"]));
        state.handle_key(&key(KeyCode::Enter));
        state.handle_key(&key(KeyCode::End));
        state.handle_key(&key(KeyCode::Enter));
        assert_eq!(state.shortcut_labels(), ["Ctrl+S save", "Esc back"]);
        state.handle_paste("Find it. ");
        let saved = ctrl_s(&mut state);
        assert!(saved.contains("prompt: () => \"Find it. "), "{saved}");
        match &state.current().unwrap().prompt {
            SettingValue::Literal(text) => assert!(text.starts_with("Find it. "), "{text}"),
            other => panic!("expected plain text, got {other:?}"),
        }
    }

    #[test]
    fn adding_and_removing_a_step_changes_the_text() {
        let mut state = BenchState::new("demo".to_string(), real_source(&["scout"]));
        state.handle_key(&key(KeyCode::Char('+')));
        for c in "build".chars() {
            state.handle_key(&key(KeyCode::Char(c)));
        }
        let BenchOutcome::Save(text) = state.handle_key(&key(KeyCode::Enter)) else {
            panic!("adding a step saves");
        };
        assert!(text.contains("build: agent("), "{text}");
        assert!(text.contains("prompt: () => \""), "{text}");
        assert_eq!(ids(&state), ["scout", "build"]);

        // The new step is the one selected.
        state.handle_key(&key(KeyCode::Char('-')));
        let BenchOutcome::Save(text) = state.handle_key(&key(KeyCode::Char('y'))) else {
            panic!("removing a step saves");
        };
        assert!(!text.contains("build: agent("), "{text}");
        assert_eq!(ids(&state), ["scout"]);
    }

    #[test]
    fn the_menu_lists_copy_rename_design_and_the_panels() {
        let state = message_viewer_return();
        let items = state.menu_items().expect("menu on the step list");
        for item in [
            MenuItem::action("Add a step", KeyCode::Char('+')),
            MenuItem::action("Remove this step", KeyCode::Char('-')),
            MenuItem::action("Duplicate this workflow", KeyCode::Char('d')),
            MenuItem::action("Rename this workflow", KeyCode::Char('R')),
            MenuItem::action("Delete this workflow", KeyCode::Char('X')),
            MenuItem::action("Design with an agent", KeyCode::Char('e')),
            MenuItem::action("All runs", KeyCode::Char('a')),
            MenuItem::action("Sessions", KeyCode::Char('s')),
            MenuItem::toggle("Recent runs", KeyCode::Char('4'), false),
        ] {
            assert!(items.contains(&item), "{item:?}");
        }
    }

    #[test]
    fn the_letters_of_home_do_the_same_here() {
        let mut state = message_viewer_return();
        assert_eq!(state.handle_key(&key(KeyCode::Char('a'))), BenchOutcome::AllRuns);
        assert_eq!(state.handle_key(&key(KeyCode::Char('s'))), BenchOutcome::Sessions);
        assert_eq!(state.handle_key(&key(KeyCode::Char('d'))), BenchOutcome::Duplicate);
        assert_eq!(state.handle_key(&key(KeyCode::Char('X'))), BenchOutcome::Delete);
    }

    const SHARED_TOOLS: &str = r#"const WORK_TOOLS = ["Read", "Grep", "Bash(rg:*)"];
export default defineWorkflow({
  name: "demo",
  startAt: "scout",
  nodes: {
    scout: agent({ agent: "claude", allowedTools: WORK_TOOLS, prompt: () => "Find it." }),
    build: agent({ agent: "claude", allowedTools: [...WORK_TOOLS, "Edit", "Task"], prompt: () => "Build it." }),
  },
  edges: [],
});
"#;

    #[test]
    fn tools_from_a_shared_list_show_each_tool_and_change_on_this_step_only() {
        let mut state = BenchState::new("demo".to_string(), SHARED_TOOLS.to_string());
        // The settings panel names every tool the step has, and its Bash limit.
        let text = draw(&mut state, 80);
        for part in ["Read", "Grep", "rg only"] {
            assert!(text.contains(part), "no {part:?} in\n{text}");
        }

        // The popup has a row for each of them, and for the tools the other steps use.
        state.handle_key(&key(KeyCode::Enter));
        let Mode::Popup(popup) = &state.mode else {
            panic!("the settings are open");
        };
        assert_eq!(popup.tools, ["Read", "Edit", "Grep", "Task"]);
        // Model, Session, Read, Edit, then Grep.
        for _ in 0..4 {
            state.handle_key(&key(KeyCode::Down));
        }
        let text = draw(&mut state, 80);
        for part in ["Grep", "Task", "Bash", "WORK_TOOLS"] {
            assert!(text.contains(part), "no {part:?} in\n{text}");
        }

        // Turning Grep off writes this step's own list; the shared one stays.
        let BenchOutcome::Save(saved) = state.handle_key(&key(KeyCode::Char(' '))) else {
            panic!("a tool from a shared list can be changed");
        };
        assert!(saved.contains("allowedTools: [\"Read\", \"Bash(rg:*)\"]"), "{saved}");
        assert!(saved.contains("const WORK_TOOLS = [\"Read\", \"Grep\", \"Bash(rg:*)\"];"), "{saved}");
        assert!(saved.contains("[...WORK_TOOLS, \"Edit\", \"Task\"]"), "{saved}");
        let text = draw(&mut state, 80);
        assert!(!text.contains("WORK_TOOLS"), "{text}");

        // Its row is still there, and turns it on again.
        let BenchOutcome::Save(saved) = state.handle_key(&key(KeyCode::Char(' '))) else {
            panic!("the tool turns on again");
        };
        assert!(saved.contains("allowedTools: [\"Read\", \"Bash(rg:*)\", \"Grep\"]"), "{saved}");
    }

    #[test]
    fn tools_computed_by_code_say_so_in_whole_sentences_and_ask_before_replacing() {
        let source = SHARED_TOOLS.replace("allowedTools: WORK_TOOLS", "allowedTools: pickTools()");
        let mut state = BenchState::new("demo".to_string(), source);
        state.handle_key(&key(KeyCode::Enter));
        state.handle_key(&key(KeyCode::Down));
        state.handle_key(&key(KeyCode::Down));
        let text = draw(&mut state, 80);
        assert!(text.contains("This value is computed by code:"), "{text}");
        assert!(text.contains("pickTools()"), "{text}");

        assert_eq!(state.handle_key(&key(KeyCode::Char(' '))), BenchOutcome::Changed);
        assert_eq!(state.shortcut_labels(), ["Space replace the code", "Esc keep it"]);
        assert!(draw(&mut state, 80).contains("Replace the code with a value?"));
        let BenchOutcome::Save(saved) = state.handle_key(&key(KeyCode::Char(' '))) else {
            panic!("the second Space replaces the code");
        };
        assert!(saved.contains("allowedTools: [\"Read\"]"), "{saved}");
    }
}
