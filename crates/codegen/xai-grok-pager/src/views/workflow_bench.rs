//! The workflow bench: one column of step names, a settings popup over it, and a
//! full-text editor for a step's prompt. It holds the workflow text and never touches disk;
//! the pager saves what `BenchOutcome::Save` hands back.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use xai_grok_pager_render::theme::Theme;

use super::action_menu::MenuItem;
use super::workflow_source::{self, Setting, SettingValue, Step};

// A Claude step spells its tools with capitals; a Pi step (no `agent` key) in lower case.
const TOOL_READ: &str = "Read";
const TOOL_EDIT: &str = "Edit";
const TOOL_BASH: &str = "Bash";
const TOOL_BASH_GORTEX: &str = "Bash(ssh sab-air gortex:*)";

const MODELS: [&str; 5] = ["sonnet", "opus", "haiku", "fable", ""];
/// Session names offered besides the ones already used in the file; empty is a fresh session.
const SESSION: &str = "work";
const CALL_LIMIT_STEP: u32 = 5;
const CALL_LIMIT_MAX: u32 = 100;

const POPUP_W: u16 = 38;
const POPUP_H: u16 = 12;
const LABEL_W: u16 = 13;

const MARKER: &str = "\u{25B8}";
const CURSOR: &str = "\u{258F}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BenchOutcome {
    Unchanged,
    Changed,
    Save(String),
    Close,
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Model,
    Session,
    Read,
    Edit,
    Bash,
    CallLimit,
    Prompt,
}

const ROWS: [Row; 7] = [
    Row::Model,
    Row::Session,
    Row::Read,
    Row::Edit,
    Row::Bash,
    Row::CallLimit,
    Row::Prompt,
];
const PROMPT_ROW: usize = 6;

impl Row {
    fn label(self) -> &'static str {
        match self {
            Row::Model => "Model",
            Row::Session => "Session",
            Row::Read => "Read",
            Row::Edit => "Edit",
            Row::Bash => "Bash",
            Row::CallLimit => "Call limit",
            Row::Prompt => "Prompt",
        }
    }
}

#[derive(Debug, Clone)]
struct Popup {
    row: usize,
    /// Digits being typed into Call limit.
    typing: Option<String>,
    /// A Code value is selected and Space has asked once.
    confirm: bool,
}

impl Popup {
    fn at(row: usize) -> Self {
        Self {
            row,
            typing: None,
            confirm: false,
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
    read_only: bool,
}

fn byte_at(s: &str, col: usize) -> usize {
    s.char_indices().nth(col).map(|(i, _)| i).unwrap_or(s.len())
}

impl Editor {
    fn new(step: &str, text: &str, read_only: bool) -> Self {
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
            read_only,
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

/// 0 off, 1 gortex only, 2 on, 3 limited (some other `Bash(...)` entry).
fn bash_state(claude: bool, tools: &[String]) -> u8 {
    if has(tools, &spell(claude, TOOL_BASH)) {
        2
    } else if claude && has(tools, TOOL_BASH_GORTEX) {
        1
    } else if claude && tools.iter().any(|t| t.starts_with("Bash(")) {
        3
    } else {
        0
    }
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

fn flag_text(step: &Step, name: &str) -> (String, bool) {
    match &step.tools {
        None => ("\u{2014}".to_string(), true),
        Some(t) => (
            if has(t, &spell(step.claude, name)) { "on" } else { "off" }.to_string(),
            false,
        ),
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
        Row::Read => flag_text(step, TOOL_READ),
        Row::Edit => flag_text(step, TOOL_EDIT),
        Row::Bash => match &step.tools {
            None => ("\u{2014}".to_string(), true),
            Some(t) => (
                match bash_state(step.claude, t) {
                    3 => "limited",
                    2 => "on",
                    1 => "gortex only",
                    _ => "off",
                }
                .to_string(),
                false,
            ),
        },
        Row::CallLimit => setting_text(&step.call_limit),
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
        }
    }

    pub fn name(&self) -> &str {
        &self.name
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
        if !matches!(self.mode, Mode::Steps) {
            return None;
        }
        let mut items = Vec::new();
        if !self.steps.is_empty() {
            items.push(MenuItem::action("Step settings", KeyCode::Enter));
            items.push(MenuItem::action("Run this workflow", KeyCode::Char('r')));
        }
        items.push(MenuItem::action("Add a step", KeyCode::Char('a')));
        if !self.steps.is_empty() {
            items.push(MenuItem::action("Remove this step", KeyCode::Char('d')));
        }
        items.push(MenuItem::action("All runs", KeyCode::F(4)));
        items.push(MenuItem::action("Top", KeyCode::Home));
        items.push(MenuItem::action("Bottom", KeyCode::Char('G')));
        Some(items)
    }

    pub fn shortcut_labels(&self) -> Vec<String> {
        let labels: &[&str] = match &self.mode {
            Mode::Steps => &["\u{21B5} settings", "r run", "g menu"],
            Mode::Popup(_)
                if self.current().is_some_and(|s| s.kind == workflow_source::StepKind::Code) =>
            {
                &["Esc back"]
            }
            Mode::Popup(_) => &["Space change", "\u{21B5} open", "Esc back"],
            Mode::Editor(e) if e.read_only => &["Esc back"],
            Mode::Editor(_) => &["Ctrl+S save", "Esc back"],
            Mode::Add(_) => &["\u{21B5} add", "Esc cancel"],
            Mode::Remove => &["y yes", "Esc no"],
        };
        labels.iter().map(|s| s.to_string()).collect()
    }

    fn current(&self) -> Option<&Step> {
        self.steps.get(self.selected)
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

    fn write_tools(&mut self, id: &str, tools: Vec<String>) -> BenchOutcome {
        let result = workflow_source::set_tools(&self.source, id, &tools);
        self.apply(result, None)
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> BenchOutcome {
        if key.kind == KeyEventKind::Release {
            return BenchOutcome::Unchanged;
        }
        self.notice = None;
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
            Mode::Editor(e) if !e.read_only => {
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

    fn steps_key(&mut self, key: &KeyEvent) -> BenchOutcome {
        let plain = is_plain(key);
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
                self.mode = Mode::Popup(Popup::at(0));
                BenchOutcome::Changed
            }
            KeyCode::Char('a') if plain => {
                self.mode = Mode::Add(String::new());
                BenchOutcome::Changed
            }
            KeyCode::Char('d') if plain && !self.steps.is_empty() => {
                self.mode = Mode::Remove;
                BenchOutcome::Changed
            }
            KeyCode::Char('r') if plain && !self.steps.is_empty() => BenchOutcome::Run,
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
        let on_limit = ROWS[p.row] == Row::CallLimit;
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
                p.row = (p.row + 1).min(ROWS.len() - 1);
                p.confirm = false;
                BenchOutcome::Changed
            }
            KeyCode::Up | KeyCode::Char('k') if plain && p.typing.is_none() => {
                p.row = p.row.saturating_sub(1);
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
        let row = ROWS[p.row];
        if row == Row::Prompt {
            let editor = match &step.prompt {
                SettingValue::Literal(t) => Editor::new(&step.id, t, false),
                SettingValue::Unset => Editor::new(&step.id, "", false),
                SettingValue::Code(e) => Editor::new(&step.id, e, true),
            };
            self.mode = Mode::Editor(editor);
            return BenchOutcome::Changed;
        }
        let is_code = row_code(&step, row).is_some();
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
            Row::Read | Row::Edit => {
                let base = if row == Row::Read { TOOL_READ } else { TOOL_EDIT };
                let name = spell(step.claude, base);
                // Every tool the popup does not show stays as it is.
                let mut tools = step.tools.clone().unwrap_or_default();
                if has(&tools, &name) {
                    tools.retain(|t| *t != name);
                } else {
                    tools.push(name);
                }
                self.write_tools(&id, tools)
            }
            Row::Bash => {
                let claude = step.claude;
                let mut tools = step.tools.clone().unwrap_or_default();
                // off -> gortex only -> on -> off; a Pi step only has off and on.
                let next = match bash_state(claude, &tools) {
                    0 if claude => 1,
                    0 => 2,
                    1 => 2,
                    _ => 0,
                };
                tools.retain(|t| !is_bash(claude, t));
                match next {
                    1 => tools.push(TOOL_BASH_GORTEX.to_string()),
                    2 => tools.push(spell(claude, TOOL_BASH)),
                    _ => {}
                }
                self.write_tools(&id, tools)
            }
            Row::Prompt => BenchOutcome::Changed,
        };
        self.mode = Mode::Popup(p);
        outcome
    }

    fn editor_key(&mut self, mut e: Editor, key: &KeyEvent) -> BenchOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let back = |state: &mut Self| state.mode = Mode::Popup(Popup::at(PROMPT_ROW));
        match key.code {
            KeyCode::Esc => {
                back(self);
                return BenchOutcome::Changed;
            }
            KeyCode::Char('s') if ctrl => {
                if e.read_only {
                    self.mode = Mode::Editor(e);
                    return BenchOutcome::Unchanged;
                }
                let text = e.text();
                if text == e.original {
                    back(self);
                    return BenchOutcome::Changed;
                }
                let id = e.step.clone();
                let outcome = self.set(&id, Setting::Prompt, &text, false);
                if matches!(outcome, BenchOutcome::Save(_)) {
                    back(self);
                } else {
                    self.mode = Mode::Editor(e);
                }
                return outcome;
            }
            KeyCode::Up => e.up(),
            KeyCode::Down => e.down(),
            KeyCode::Left if !e.read_only => e.left(),
            KeyCode::Right if !e.read_only => e.right(),
            KeyCode::Home if !e.read_only => e.col = 0,
            KeyCode::End if !e.read_only => e.col = e.line_len(e.row),
            KeyCode::Enter if !e.read_only => e.newline(),
            KeyCode::Backspace if !e.read_only => e.backspace(),
            KeyCode::Delete if !e.read_only => e.delete(),
            KeyCode::Tab if !e.read_only => e.insert_text("  "),
            KeyCode::Char(c) if !e.read_only && !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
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
                let result = workflow_source::add_step(&self.source, after.as_deref(), &id);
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
        put(
            buf,
            x,
            area.y,
            w,
            &self.name,
            Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD),
        );

        let list_top = area.y + 2;
        let list_h = (area.height as usize).saturating_sub(4);
        if let Some(problem) = &self.problem {
            put(buf, x, list_top, w, problem, Style::default().fg(theme.warning));
        } else if self.steps.is_empty() {
            put(buf, x, list_top, w, "no steps  a add", Style::default().fg(theme.gray));
        } else if list_h > 0 {
            if self.selected < self.scroll {
                self.scroll = self.selected;
            }
            if self.selected >= self.scroll + list_h {
                self.scroll = self.selected + 1 - list_h;
            }
            for (i, step) in self.steps.iter().enumerate().skip(self.scroll).take(list_h) {
                let y = list_top + (i - self.scroll) as u16;
                let selected = i == self.selected;
                if selected {
                    put(buf, x, y, 1, MARKER, Style::default().fg(theme.accent_assistant));
                }
                let style = if selected {
                    Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme.text_secondary)
                };
                put(buf, x + 2, y, w.saturating_sub(2), &step.id, style);
            }
        }

        if let (Mode::Popup(p), Some(step)) = (&self.mode, self.steps.get(self.selected)) {
            render_popup(buf, area, p, step, theme);
        }

        let footer_y = area.y + area.height - 1;
        if let Some(notice) = self.notice.as_deref() {
            put(buf, x, footer_y, w, notice, Style::default().fg(theme.warning));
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

fn render_popup(buf: &mut Buffer, area: Rect, p: &Popup, step: &Step, theme: &Theme) {
    let w = area.width.saturating_sub(2).min(POPUP_W);
    let h = area.height.min(POPUP_H);
    if w < 20 || h < 6 {
        return;
    }
    let px = area.x + (area.width - w) / 2;
    let py = area.y + (area.height - h) / 2;
    let clear = Style::reset().bg(theme.bg_base).fg(theme.text_primary);
    let border = Style::default().fg(theme.selection_border);
    let inner_w = (w - 2) as usize;
    for y in py..py + h {
        buf.set_string(px, y, " ".repeat(w as usize), clear);
    }
    let title = format!(" {} ", step.id);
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

    if step.kind == workflow_source::StepKind::Code {
        let dim = Style::default().fg(theme.gray);
        let text = Style::default().fg(theme.text_primary);
        put(buf, px + 2, py + 2, w - 4, "Runs code, not an agent.", text);
        put(buf, px + 2, py + 3, w - 4, "Change it in the workflow file.", dim);
        put(buf, px + 2, py + h - 2, w - 4, "Esc back", dim);
        return;
    }

    let value_x = px + 4 + LABEL_W;
    let value_w = (px + w - 1).saturating_sub(value_x);
    let rows_end = py + h - 3;
    for (i, row) in ROWS.iter().enumerate() {
        let y = py + 2 + i as u16;
        if y >= rows_end {
            break;
        }
        let selected = i == p.row;
        if selected {
            put(buf, px + 2, y, 1, MARKER, Style::default().fg(theme.accent_assistant));
        }
        let label_style = if selected {
            Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_secondary)
        };
        put(buf, px + 4, y, LABEL_W, row.label(), label_style);
        let (text, dim) = match (&p.typing, selected) {
            (Some(t), true) => (format!("{t}{CURSOR}"), false),
            _ => row_value(step, *row),
        };
        let value_style = if dim {
            Style::default().fg(theme.gray)
        } else {
            Style::default().fg(theme.text_primary)
        };
        put(buf, value_x, y, value_w, &text, value_style);
    }
    let selected_row = ROWS[p.row];
    if let Some(expr) = row_code(step, selected_row) {
        let first = expr.lines().next().unwrap_or("");
        put(
            buf,
            px + 2,
            py + h - 3,
            w - 4,
            &format!("= {first}"),
            Style::default().fg(theme.gray),
        );
    }
    let hint = if p.typing.is_some() {
        "digits   \u{21B5} set   Esc cancel"
    } else if p.confirm {
        "Replace code? Space yes   Esc no"
    } else {
        "Space change   \u{21B5} open   Esc back"
    };
    let hint_style = if p.confirm {
        Style::default().fg(theme.warning)
    } else {
        Style::default().fg(theme.gray)
    };
    put(buf, px + 2, py + h - 2, w - 4, hint, hint_style);
}

fn render_editor(buf: &mut Buffer, area: Rect, e: &mut Editor, theme: &Theme, notice: Option<&str>) {
    let x = area.x + 1;
    let w = area.width.saturating_sub(2);
    let title = if e.read_only {
        format!("{} \u{00B7} prompt \u{00B7} code, read only", e.step)
    } else {
        format!("{} \u{00B7} prompt", e.step)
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
        if e.row < e.top {
            e.top = e.row;
        }
        if e.row >= e.top + view_h {
            e.top = e.row + 1 - view_h;
        }
        let hx = e.col.saturating_sub((w as usize).saturating_sub(2));
        let text_style = Style::default().fg(theme.text_primary);
        for (i, line) in e.lines.iter().enumerate().skip(e.top).take(view_h) {
            let y = area.y + 2 + (i - e.top) as u16;
            let shown: String = line.chars().skip(hx).collect();
            put(buf, x, y, w, &shown, text_style);
            if i == e.row && !e.read_only {
                let at = e.col - hx;
                if at < w as usize {
                    let ch = line.chars().nth(e.col).unwrap_or(' ');
                    buf.set_string(
                        x + at as u16,
                        y,
                        ch.to_string(),
                        text_style.add_modifier(Modifier::REVERSED),
                    );
                }
            }
        }
    }
    let footer_y = area.y + area.height - 1;
    if let Some(n) = notice {
        put(buf, x, footer_y, w, n, Style::default().fg(theme.warning));
    } else {
        let hint = if e.read_only { "Esc back" } else { "Ctrl+S save   Esc back" };
        put(buf, x, footer_y, w, hint, Style::default().fg(theme.gray));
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
    fn bench_lists_steps_at_80_and_40() {
        for width in [80u16, 40] {
            let mut s = message_viewer_return();
            let t = draw(&mut s, width);
            assert!(t.contains("message-viewer-return"), "{width}: {t}");
            assert!(t.contains("\u{25B8} scout"), "{width}: {t}");
            assert!(t.contains("land"), "{width}: {t}");
            // The hints are drawn once, by the modal footer.
            assert!(!t.contains("r run"), "{width}: {t}");
        }
        let s = message_viewer_return();
        assert_eq!(
            s.shortcut_labels(),
            ["\u{21B5} settings", "r run", "g menu"]
        );
    }

    #[test]
    fn popup_on_scout_at_80_and_40() {
        for width in [80u16, 40] {
            let mut s = message_viewer_return();
            assert_eq!(s.handle_key(&key(KeyCode::Enter)), BenchOutcome::Changed);
            let t = draw(&mut s, width);
            for want in ["\u{256D}", "scout", "Model", "sonnet", "gortex only", "Call limit", "15", "Prompt", "open", "Esc back"] {
                assert!(t.contains(want), "{width}: missing {want}\n{t}");
            }
        }
    }

    #[test]
    fn popup_on_a_code_step_offers_no_agent_settings() {
        let step = Step {
            kind: workflow_source::StepKind::Code,
            claude: false,
            ..agent("apply")
        };
        let mut s = BenchState::stub("w", vec![step]);
        s.handle_key(&key(KeyCode::Enter));
        let t = draw(&mut s, 80);
        assert!(t.contains("Runs code, not an agent."), "{t}");
        assert!(!t.contains("Model") && !t.contains("Call limit"), "{t}");
        assert_eq!(s.shortcut_labels(), ["Esc back"]);
        s.handle_key(&key(KeyCode::Char('j')));
        assert!(draw(&mut s, 80).contains("Runs code"));
        s.handle_key(&key(KeyCode::Esc));
        assert!(!draw(&mut s, 80).contains("Runs code"));
    }

    #[test]
    fn popup_on_a_code_prompt_shows_code_and_expression() {
        for width in [80u16, 40] {
            let mut step = scout();
            step.prompt = SettingValue::Code("buildPrompt(ctx)".into());
            let mut s = BenchState::stub("w", vec![step]);
            s.handle_key(&key(KeyCode::Enter));
            for _ in 0..PROMPT_ROW {
                s.handle_key(&key(KeyCode::Down));
            }
            let t = draw(&mut s, width);
            assert!(t.contains("code"), "{width}: {t}");
            assert!(t.contains("= buildPrompt(ctx)"), "{width}: {t}");
        }
    }

    #[test]
    fn code_prompt_opens_read_only() {
        let mut step = scout();
        step.prompt = SettingValue::Code("buildPrompt(ctx)".into());
        let mut s = BenchState::stub("w", vec![step]);
        s.handle_key(&key(KeyCode::Enter));
        for _ in 0..PROMPT_ROW {
            s.handle_key(&key(KeyCode::Down));
        }
        s.handle_key(&key(KeyCode::Enter));
        let t = draw(&mut s, 80);
        assert!(t.contains("read only"), "{t}");
        assert!(t.contains("buildPrompt(ctx)"), "{t}");
        assert_eq!(s.handle_key(&key(KeyCode::Char('x'))), BenchOutcome::Unchanged);
    }

    #[test]
    fn empty_bench_says_so() {
        for width in [80u16, 40] {
            let mut s = BenchState::stub("new", Vec::new());
            let t = draw(&mut s, width);
            assert!(t.contains("no steps  a add"), "{width}: {t}");
        }
    }

    #[test]
    fn add_field_and_remove_confirm_render() {
        for width in [80u16, 40] {
            let mut s = message_viewer_return();
            s.handle_key(&key(KeyCode::Char('a')));
            assert!(draw(&mut s, width).contains("new step id"), "{width}");
            s.handle_key(&key(KeyCode::Esc));
            s.handle_key(&key(KeyCode::Char('d')));
            let t = draw(&mut s, width);
            assert!(t.contains("remove scout"), "{width}: {t}");
            assert_eq!(s.shortcut_labels(), ["y yes", "Esc no"]);
        }
    }

    #[test]
    fn down_moves_marker_and_enter_esc_open_and_close_popup() {
        let mut s = message_viewer_return();
        assert_eq!(s.handle_key(&key(KeyCode::Down)), BenchOutcome::Changed);
        let t = draw(&mut s, 80);
        assert!(t.contains("\u{25B8} build"), "{t}");
        s.handle_key(&key(KeyCode::Enter));
        assert!(draw(&mut s, 80).contains("\u{256D}"));
        s.handle_key(&key(KeyCode::Esc));
        assert!(!draw(&mut s, 80).contains("\u{256D}"));
        assert_eq!(s.handle_key(&key(KeyCode::Esc)), BenchOutcome::Close);
    }

    #[test]
    fn enter_on_prompt_opens_the_editor() {
        let mut s = message_viewer_return();
        s.handle_key(&key(KeyCode::Enter));
        for _ in 0..PROMPT_ROW {
            s.handle_key(&key(KeyCode::Down));
        }
        s.handle_key(&key(KeyCode::Enter));
        let t = draw(&mut s, 80);
        assert!(t.contains("Find the code."), "{t}");
        assert!(t.contains("Ctrl+S save"), "{t}");
        s.handle_key(&key(KeyCode::Esc));
        assert!(draw(&mut s, 80).contains("\u{256D}"));
    }

    #[test]
    fn space_on_edit_flips_off_to_on() {
        let mut s = BenchState::new("demo".into(), real_source(&["scout", "build"]));
        s.handle_key(&key(KeyCode::Enter));
        for _ in 0..3 {
            s.handle_key(&key(KeyCode::Down));
        }
        let outcome = s.handle_key(&key(KeyCode::Char(' ')));
        assert!(matches!(outcome, BenchOutcome::Save(_)), "{outcome:?}");
        let tools = s.steps[0].tools.clone().unwrap_or_default();
        assert!(tools.iter().any(|t| t == TOOL_EDIT), "{tools:?}");
    }

    #[test]
    fn a_then_a_name_adds_a_step_after_the_selection() {
        let mut s = BenchState::new("demo".into(), real_source(&["scout", "build"]));
        s.handle_key(&key(KeyCode::Char('a')));
        for c in "check".chars() {
            s.handle_key(&key(KeyCode::Char(c)));
        }
        let outcome = s.handle_key(&key(KeyCode::Enter));
        assert!(matches!(outcome, BenchOutcome::Save(_)), "{outcome:?}");
        let ids: Vec<&str> = s.steps.iter().map(|st| st.id.as_str()).collect();
        assert_eq!(ids, ["scout", "check", "build"]);
        assert_eq!(s.current().map(|st| st.id.as_str()), Some("check"));
    }

    #[test]
    fn remove_asks_then_removes() {
        let mut s = BenchState::new("demo".into(), real_source(&["scout", "build"]));
        s.handle_key(&key(KeyCode::Char('d')));
        let outcome = s.handle_key(&key(KeyCode::Char('y')));
        assert!(matches!(outcome, BenchOutcome::Save(_)), "{outcome:?}");
        assert_eq!(s.steps.len(), 1);
    }

    #[test]
    fn call_limit_steps_by_five() {
        assert_eq!(stepped_limit(&SettingValue::Unset), "5");
        assert_eq!(stepped_limit(&SettingValue::Literal("15".into())), "20");
        assert_eq!(stepped_limit(&SettingValue::Literal("100".into())), "");
        assert_eq!(typed_limit("0"), "");
        assert_eq!(typed_limit("42"), "42");
    }

    #[test]
    fn code_value_asks_once_before_replacing() {
        let mut step = scout();
        step.model = SettingValue::Code("pick(ctx)".into());
        let mut s = BenchState::stub("w", vec![step]);
        s.handle_key(&key(KeyCode::Enter));
        assert_eq!(s.handle_key(&key(KeyCode::Char(' '))), BenchOutcome::Changed);
        assert!(draw(&mut s, 80).contains("Replace code?"));
        s.handle_key(&key(KeyCode::Esc));
        assert!(draw(&mut s, 80).contains("Space change"));
    }
}
