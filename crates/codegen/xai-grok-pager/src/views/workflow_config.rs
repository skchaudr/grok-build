//! Interactive JSON input editor for workflow launches.
//!
//! The editor owns one JSON object, which becomes the workflow input unchanged. It opens on a
//! review of that object and launches only on an explicit Enter there. The caller lists the input
//! keys the workflow accepts; only those are offered as fields. The editor never claims that an
//! input overrides a step whose agent, model, harness or tools the workflow fixes.
//!
//! The integrator routes key and paste events here, renders the editor, and acts on
//! [`WorkflowConfigOutcome::Approved`] or [`WorkflowConfigOutcome::Cancelled`]. The editor does no
//! I/O.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use serde_json::{Map, Value};

const FIXED_NODE_NOTE: &str = "Input is passed to the workflow unchanged. Steps whose agent, model, harness or tools are fixed by the workflow keep them.";
const ROUTING_KEYS: [&str; 4] = ["agent", "model", "harness", "allowedTools"];
const REVIEW_SCROLL_STEP: usize = 5;

/// How the value of an accepted input key is entered and checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowInputKind {
    /// Free text that may span lines, such as a task or brief.
    Text,
    /// A single-line value, such as an agent, model or harness name.
    Identifier,
    /// A list of exact tool names, such as allowedTools.
    ToolList,
    Boolean,
    Integer,
}

/// An input key the workflow accepts, as declared by the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowInputKey {
    pub key: String,
    pub kind: WorkflowInputKind,
    pub required: bool,
    pub description: Option<String>,
}

impl WorkflowInputKey {
    pub fn new(key: impl Into<String>, kind: WorkflowInputKind) -> Self {
        Self {
            key: key.into(),
            kind,
            required: false,
            description: None,
        }
    }

    pub fn require(mut self) -> Self {
        self.required = true;
        self
    }

    pub fn describe(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// An input the workflow's code reads whose value has no field here, such as a list. It is
/// typed into the JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonInput {
    pub key: String,
    pub required: bool,
    /// Its type as the workflow writes it, when it declares one.
    pub shape: Option<String>,
}

/// Result of processing a key or paste event.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkflowConfigOutcome {
    /// No state change, skip redraw.
    Unchanged,
    /// Event was consumed and a redraw is needed.
    Changed,
    /// User reviewed the input and pressed Enter; launch the workflow with this object.
    Approved(Value),
    /// User cancelled; launch nothing.
    Cancelled,
}

/// Styles the integrator maps from its theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowConfigStyles {
    pub base: Style,
    pub title: Style,
    pub dim: Style,
    pub accent: Style,
    pub warning: Style,
    pub error: Style,
    pub cursor: Style,
}

impl Default for WorkflowConfigStyles {
    fn default() -> Self {
        Self {
            base: Style::default(),
            title: Style::default().add_modifier(Modifier::BOLD),
            dim: Style::default().fg(Color::DarkGray),
            accent: Style::default().fg(Color::Cyan),
            warning: Style::default().fg(Color::Yellow),
            error: Style::default().fg(Color::Red),
            cursor: Style::default().add_modifier(Modifier::REVERSED),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Review,
    Json,
    Field(usize),
}

#[derive(Debug, Clone)]
pub struct WorkflowConfigEditor {
    workflow: String,
    accepted: Vec<WorkflowInputKey>,
    /// Inputs the code reads that are typed into the JSON.
    in_json: Vec<JsonInput>,
    /// The inputs were read from the workflow's code, which may need one without saying so.
    from_code: bool,
    input: Map<String, Value>,
    mode: Mode,
    selected: usize,
    scroll: usize,
    buffer: TextBuffer,
    error: Option<String>,
    finished: bool,
}

impl WorkflowConfigEditor {
    /// `accepted` lists the input keys the workflow's schema declares. Only these are offered as
    /// fields; any other key can still be typed into the JSON and is passed through.
    pub fn new(workflow: impl Into<String>, accepted: Vec<WorkflowInputKey>) -> Self {
        Self {
            workflow: workflow.into(),
            accepted,
            in_json: Vec::new(),
            from_code: false,
            input: Map::new(),
            mode: Mode::Review,
            selected: 0,
            scroll: 0,
            buffer: TextBuffer::default(),
            error: None,
            finished: false,
        }
    }

    /// The accepted keys were read from the workflow's code, with `in_json` beside them. Enter
    /// then launches only once one of them is set, and every required one.
    pub fn read_from_code(mut self, in_json: Vec<JsonInput>) -> Self {
        self.in_json = in_json;
        self.from_code = true;
        self
    }

    /// Starts from an existing input object. A value that is not an object is ignored.
    pub fn with_initial_input(mut self, input: Value) -> Self {
        if let Value::Object(map) = input {
            self.input = map;
        }
        self
    }

    /// The current input object, as last accepted into the review.
    pub fn input(&self) -> &Map<String, Value> {
        &self.input
    }

    /// True once the editor has returned `Approved` or `Cancelled`.
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn key(&mut self, key: KeyEvent) -> WorkflowConfigOutcome {
        if self.finished || key.kind == KeyEventKind::Release {
            return WorkflowConfigOutcome::Unchanged;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return self.cancel();
        }
        match self.mode {
            Mode::Review => self.review_key(&key),
            Mode::Json => self.json_key(&key),
            Mode::Field(index) => self.field_key(index, &key),
        }
    }

    /// Inserts pasted text. Line breaks are kept wherever the target accepts several lines.
    /// Tabs become two spaces and other control characters are dropped.
    pub fn paste(&mut self, text: &str) -> WorkflowConfigOutcome {
        if self.finished {
            return WorkflowConfigOutcome::Unchanged;
        }
        match self.mode {
            Mode::Review => {
                let cleaned = sanitize(text, true);
                let trimmed = cleaned.trim();
                if trimmed.is_empty() {
                    return WorkflowConfigOutcome::Unchanged;
                }
                // Pasted JSON goes to the JSON editor; other text goes to the first free-text
                // field the workflow accepts. Neither reaches the input until the user applies it.
                let text_field = self
                    .accepted
                    .iter()
                    .position(|spec| spec.kind == WorkflowInputKind::Text);
                self.mode = match text_field {
                    Some(index) if !trimmed.starts_with('{') => {
                        self.selected = index;
                        Mode::Field(index)
                    }
                    _ => Mode::Json,
                };
                self.buffer = TextBuffer::from_text(trimmed.to_owned());
                self.error = None;
                WorkflowConfigOutcome::Changed
            }
            Mode::Json => self.insert_paste(text, true),
            Mode::Field(index) => {
                let multiline = self.accepted.get(index).is_some_and(|spec| {
                    matches!(
                        spec.kind,
                        WorkflowInputKind::Text | WorkflowInputKind::ToolList
                    )
                });
                self.insert_paste(text, multiline)
            }
        }
    }

    fn insert_paste(&mut self, text: &str, multiline: bool) -> WorkflowConfigOutcome {
        let cleaned = sanitize(text, multiline);
        if cleaned.is_empty() {
            return WorkflowConfigOutcome::Unchanged;
        }
        self.buffer.insert(&cleaned);
        self.error = None;
        WorkflowConfigOutcome::Changed
    }

    fn cancel(&mut self) -> WorkflowConfigOutcome {
        self.finished = true;
        WorkflowConfigOutcome::Cancelled
    }

    fn back_to_review(&mut self) -> WorkflowConfigOutcome {
        self.mode = Mode::Review;
        self.buffer = TextBuffer::default();
        self.error = None;
        self.scroll = 0;
        WorkflowConfigOutcome::Changed
    }

    fn review_key(&mut self, key: &KeyEvent) -> WorkflowConfigOutcome {
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
        match key.code {
            KeyCode::Esc => self.cancel(),
            KeyCode::Enter => match self.validate() {
                Ok(()) => {
                    self.finished = true;
                    WorkflowConfigOutcome::Approved(Value::Object(self.input.clone()))
                }
                Err(message) => {
                    self.error = Some(message);
                    WorkflowConfigOutcome::Changed
                }
            },
            KeyCode::Char('e') if plain => {
                self.buffer = TextBuffer::from_text(self.pretty_input());
                self.mode = Mode::Json;
                self.error = None;
                WorkflowConfigOutcome::Changed
            }
            KeyCode::Up => self.select(false),
            KeyCode::Char('k') if plain => self.select(false),
            KeyCode::Down => self.select(true),
            KeyCode::Char('j') if plain => self.select(true),
            KeyCode::Tab => self.open_field(),
            KeyCode::Char(' ') if plain => self.open_field(),
            KeyCode::Delete | KeyCode::Backspace => self.clear_selected(),
            KeyCode::Char('x') if plain => self.clear_selected(),
            KeyCode::PageUp => {
                let scroll = self.scroll.saturating_sub(REVIEW_SCROLL_STEP);
                self.set_scroll(scroll)
            }
            KeyCode::PageDown => {
                let last = self.review_lines(&WorkflowConfigStyles::default()).len();
                let scroll = (self.scroll + REVIEW_SCROLL_STEP).min(last.saturating_sub(1));
                self.set_scroll(scroll)
            }
            _ => WorkflowConfigOutcome::Unchanged,
        }
    }

    fn set_scroll(&mut self, scroll: usize) -> WorkflowConfigOutcome {
        if scroll == self.scroll {
            return WorkflowConfigOutcome::Unchanged;
        }
        self.scroll = scroll;
        WorkflowConfigOutcome::Changed
    }

    fn select(&mut self, down: bool) -> WorkflowConfigOutcome {
        if self.accepted.is_empty() {
            return WorkflowConfigOutcome::Unchanged;
        }
        let next = if down {
            (self.selected + 1).min(self.accepted.len() - 1)
        } else {
            self.selected.saturating_sub(1)
        };
        if next == self.selected {
            return WorkflowConfigOutcome::Unchanged;
        }
        self.selected = next;
        self.scroll = 0;
        WorkflowConfigOutcome::Changed
    }

    fn open_field(&mut self) -> WorkflowConfigOutcome {
        let Some(spec) = self.accepted.get(self.selected) else {
            return WorkflowConfigOutcome::Unchanged;
        };
        let text = match self.input.get(&spec.key) {
            Some(Value::String(text)) => text.clone(),
            Some(value @ (Value::Bool(_) | Value::Number(_))) => value.to_string(),
            Some(Value::Array(items)) if spec.kind == WorkflowInputKind::ToolList => {
                if items.is_empty() {
                    "[]".to_owned()
                } else {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            }
            _ => String::new(),
        };
        self.buffer = TextBuffer::from_text(text);
        self.mode = Mode::Field(self.selected);
        self.error = None;
        WorkflowConfigOutcome::Changed
    }

    fn clear_selected(&mut self) -> WorkflowConfigOutcome {
        let Some(spec) = self.accepted.get(self.selected) else {
            return WorkflowConfigOutcome::Unchanged;
        };
        if self.input.remove(&spec.key).is_none() {
            return WorkflowConfigOutcome::Unchanged;
        }
        self.error = None;
        WorkflowConfigOutcome::Changed
    }

    fn json_key(&mut self, key: &KeyEvent) -> WorkflowConfigOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            // Esc discards the edit; the reviewed input stays as it was.
            KeyCode::Esc => self.back_to_review(),
            KeyCode::Char('s') if ctrl => self.commit_json(),
            KeyCode::Enter if alt => self.commit_json(),
            KeyCode::Enter => self.insert_text("\n"),
            KeyCode::Tab => self.insert_text("  "),
            _ => self.edit_key(key),
        }
    }

    fn commit_json(&mut self) -> WorkflowConfigOutcome {
        match parse_object(&self.buffer.text) {
            Ok(map) => {
                self.input = map;
                self.back_to_review()
            }
            Err(message) => {
                self.error = Some(message);
                WorkflowConfigOutcome::Changed
            }
        }
    }

    fn field_key(&mut self, index: usize, key: &KeyEvent) -> WorkflowConfigOutcome {
        let Some(kind) = self.accepted.get(index).map(|spec| spec.kind) else {
            return self.back_to_review();
        };
        let multiline = kind == WorkflowInputKind::Text;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let newline_modifier = key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Esc => self.back_to_review(),
            KeyCode::Enter if multiline && newline_modifier => self.insert_text("\n"),
            KeyCode::Char('j') if multiline && ctrl => self.insert_text("\n"),
            KeyCode::Enter => self.commit_field(index, kind),
            _ => self.edit_key(key),
        }
    }

    fn commit_field(&mut self, index: usize, kind: WorkflowInputKind) -> WorkflowConfigOutcome {
        let text = self.buffer.text.trim();
        let value = match kind {
            WorkflowInputKind::Boolean | WorkflowInputKind::Integer => {
                if text.is_empty() {
                    None
                } else {
                    let value = serde_json::from_str(text).unwrap_or(Value::Null);
                    if let Err(message) = check_kind(&self.accepted[index], &value) {
                        self.error = Some(message);
                        return WorkflowConfigOutcome::Changed;
                    }
                    Some(value)
                }
            }
            WorkflowInputKind::Text | WorkflowInputKind::Identifier => {
                if text.is_empty() {
                    None
                } else {
                    Some(Value::String(text.to_owned()))
                }
            }
            WorkflowInputKind::ToolList => match parse_tool_list(text) {
                Ok(value) => value,
                Err(message) => {
                    self.error = Some(message);
                    return WorkflowConfigOutcome::Changed;
                }
            },
        };
        let key = self.accepted[index].key.clone();
        // An empty entry removes the key, so the workflow's own default applies.
        match value {
            Some(value) => {
                self.input.insert(key, value);
            }
            None => {
                self.input.remove(&key);
            }
        }
        self.back_to_review()
    }

    fn insert_text(&mut self, text: &str) -> WorkflowConfigOutcome {
        self.buffer.insert(text);
        self.error = None;
        WorkflowConfigOutcome::Changed
    }

    fn edit_key(&mut self, key: &KeyEvent) -> WorkflowConfigOutcome {
        if !self.buffer.handle_key(key) {
            return WorkflowConfigOutcome::Unchanged;
        }
        self.error = None;
        WorkflowConfigOutcome::Changed
    }

    fn pretty_input(&self) -> String {
        serde_json::to_string_pretty(&self.input).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Checks the input against the keys the caller declared. Undeclared keys are not checked.
    fn validate(&self) -> Result<(), String> {
        for spec in &self.accepted {
            match self.input.get(&spec.key) {
                None | Some(Value::Null) => {
                    if spec.required {
                        return Err(format!("Required: {}", spec.key));
                    }
                }
                Some(value) => check_kind(spec, value)?,
            }
        }
        let unset = |key: &str| matches!(self.input.get(key), None | Some(Value::Null));
        for spec in &self.in_json {
            if spec.required && unset(&spec.key) {
                return Err(format!("Required: {} (press e and add it to the JSON)", spec.key));
            }
        }
        Ok(())
    }

    fn undeclared_keys(&self) -> Vec<&str> {
        self.input
            .keys()
            .map(String::as_str)
            .filter(|key| !self.accepted.iter().any(|spec| spec.key == *key))
            .filter(|key| !self.in_json.iter().any(|spec| spec.key == *key))
            // With no declared keys, only the routing keys are worth a warning.
            .filter(|key| !self.accepted.is_empty() || ROUTING_KEYS.contains(key))
            .collect()
    }

    fn review_lines(&self, styles: &WorkflowConfigStyles) -> Vec<(String, Style)> {
        let mut lines = Vec::new();
        let has_required = self.accepted.iter().any(|s| s.required)
            || self.in_json.iter().any(|s| s.required);
        if self.accepted.is_empty() && self.in_json.is_empty() {
            lines.push((
                "No inputs needed — press Enter to launch, or e to pass custom JSON.".to_owned(),
                styles.accent,
            ));
        } else if self.accepted.is_empty() && !has_required {
            let opt: Vec<&str> = self.in_json.iter().map(|s| s.key.as_str()).collect();
            lines.push((
                format!(
                    "No required inputs — press Enter to launch now (optional: {}; press e for JSON).",
                    opt.join(", ")
                ),
                styles.accent,
            ));
        } else if !self.accepted.is_empty() {
            lines.push(("Inputs this workflow accepts".to_owned(), styles.title));
            for (index, spec) in self.accepted.iter().enumerate() {
                let marker = if index == self.selected { ">" } else { " " };
                let required = if spec.required { " (required)" } else { "" };
                let value = match self.input.get(&spec.key) {
                    Some(value) => serde_json::to_string(value).unwrap_or_else(|_| "?".to_owned()),
                    None => "not set".to_owned(),
                };
                let style = if index == self.selected {
                    styles.accent
                } else {
                    styles.base
                };
                lines.push((format!("{marker} {}{required}: {value}", spec.key), style));
                if let Some(description) = &spec.description {
                    lines.push((format!("    {description}"), styles.dim));
                }
            }
        }
        if !self.in_json.is_empty() {
            if !lines.is_empty() {
                lines.push((String::new(), styles.base));
            }
            lines.push(("Optional / JSON inputs (press e to edit)".to_owned(), styles.title));
            for spec in &self.in_json {
                let required = if spec.required { " (required)" } else { " (optional)" };
                let shape = spec.shape.as_deref().map(|s| format!(", {s}")).unwrap_or_default();
                let value = match self.input.get(&spec.key) {
                    Some(value) => serde_json::to_string(value).unwrap_or_else(|_| "?".to_owned()),
                    None => "not set".to_owned(),
                };
                lines.push((format!("  {}{required}{shape}: {value}", spec.key), styles.base));
            }
        }
        if !self.input.is_empty() {
            lines.push((String::new(), styles.base));
            lines.push(("Input JSON".to_owned(), styles.title));
            for line in self.pretty_input().lines() {
                lines.push((format!("  {line}"), styles.base));
            }
        }
        lines.push((String::new(), styles.base));
        let undeclared = self.undeclared_keys();
        if !undeclared.is_empty() {
            lines.push((
                format!(
                    "Not declared by this workflow, passed through and possibly ignored: {}",
                    undeclared.join(", ")
                ),
                styles.warning,
            ));
        }
        lines.push((FIXED_NODE_NOTE.to_owned(), styles.dim));
        lines
    }

    /// The name of the screen, for the frame the caller draws around it.
    pub fn panel_title(&self) -> String {
        match self.mode {
            Mode::Review => format!("Launch {} \u{00B7} review the input", self.workflow),
            Mode::Json => format!("Launch {} \u{00B7} edit the input JSON", self.workflow),
            Mode::Field(index) => match self.accepted.get(index) {
                Some(spec) => format!(
                    "Launch {} \u{00B7} set {} ({})",
                    self.workflow,
                    spec.key,
                    kind_hint(spec.kind)
                ),
                None => format!("Launch {}", self.workflow),
            },
        }
    }

    /// The keys of the screen, for the caller's footer. The editor draws none itself.
    pub fn shortcut_labels(&self) -> Vec<String> {
        self.key_hints().split("  ").map(str::to_owned).collect()
    }

    /// Draws the input and, in the last rows, one status: what is wrong, or what Enter does.
    /// Every line wraps. The caller draws the frame, its title and the keys.
    pub fn render(&self, area: Rect, buf: &mut Buffer, styles: &WorkflowConfigStyles) {
        let area = area.intersection(buf.area);
        if area.width == 0 || area.height == 0 {
            return;
        }
        buf.set_style(area, styles.base);

        let (status, status_style) = self.status(styles);
        let mut status_rows = wrap_words(&status, area.width as usize);
        // The status has up to a third of the rows; a short window keeps them all for the input.
        let status_h = if area.height >= 3 {
            status_rows.len().min(usize::from(area.height / 3))
        } else {
            0
        };
        status_rows.truncate(status_h);
        let status_h = status_h as u16;
        let gap = u16::from(status_h > 0 && area.height > status_h + 2);
        let body = Rect::new(area.x, area.y, area.width, area.height - status_h - gap);

        match self.mode {
            Mode::Review => self.render_review(body, buf, styles),
            Mode::Json | Mode::Field(_) => self.render_buffer(body, buf, styles),
        }
        for (row, text) in status_rows.iter().enumerate() {
            put(buf, area, area.height - status_h + row as u16, text, status_style);
        }
    }

    /// The review, each line wrapped. `scroll` counts lines, not rows, and stops where the rest
    /// fits.
    fn render_review(&self, body: Rect, buf: &mut Buffer, styles: &WorkflowConfigStyles) {
        let width = body.width as usize;
        let visible = body.height as usize;
        let lines: Vec<(Vec<String>, Style)> = self
            .review_lines(styles)
            .into_iter()
            .map(|(text, style)| (wrap_words(&text, width), style))
            .collect();
        let mut fits_from = lines.len();
        let mut used = 0usize;
        while fits_from > 0 && used + lines[fits_from - 1].0.len() <= visible {
            used += lines[fits_from - 1].0.len();
            fits_from -= 1;
        }
        let first = self.scroll.min(fits_from).min(lines.len().saturating_sub(1));
        let mut row = 0u16;
        'lines: for (texts, style) in lines.iter().skip(first) {
            for text in texts {
                if usize::from(row) >= visible {
                    break 'lines;
                }
                put(buf, body, row, text, *style);
                row += 1;
            }
        }
    }

    fn render_buffer(&self, body: Rect, buf: &mut Buffer, styles: &WorkflowConfigStyles) {
        if body.height == 0 {
            return;
        }
        // One column stays free so the cursor is visible at the end of a full row.
        let wrap_width = (body.width as usize).saturating_sub(1).max(1);
        let text = self.buffer.text.as_str();
        let cursor = self.buffer.cursor;
        let rows = wrap_rows(text, wrap_width);
        let cursor_row = rows
            .iter()
            .position(|&(start, end, last)| {
                cursor >= start && (cursor < end || (last && cursor == end))
            })
            .unwrap_or(rows.len().saturating_sub(1));
        let visible = body.height as usize;
        let top = cursor_row.saturating_sub(visible - 1);
        for (row, &(start, end, _)) in rows.iter().enumerate().skip(top).take(visible) {
            let y = (row - top) as u16;
            put(
                buf,
                body,
                y,
                text.get(start..end).unwrap_or(""),
                styles.base,
            );
            if row == cursor_row {
                let column = str_width(text.get(start..cursor).unwrap_or("")) as u16;
                if column < body.width
                    && let Some(cell) = buf.cell_mut((body.x + column, body.y + y))
                {
                    cell.set_style(styles.cursor);
                }
            }
        }
    }

    fn status(&self, styles: &WorkflowConfigStyles) -> (String, Style) {
        if let Some(error) = &self.error {
            return (error.clone(), styles.error);
        }
        match self.mode {
            Mode::Review => match self.validate() {
                Ok(()) => (
                    "Ready. Enter launches with this input.".to_owned(),
                    styles.accent,
                ),
                Err(message) => (message, styles.warning),
            },
            Mode::Json => match parse_object(&self.buffer.text) {
                Ok(_) => ("Valid JSON object.".to_owned(), styles.accent),
                Err(message) => (message, styles.warning),
            },
            Mode::Field(index) => {
                let description = self
                    .accepted
                    .get(index)
                    .and_then(|spec| spec.description.clone())
                    .unwrap_or_else(|| "Leave empty to remove the key.".to_owned());
                (description, styles.dim)
            }
        }
    }

    /// The keys, two spaces between them; `shortcut_labels` hands them out one by one.
    fn key_hints(&self) -> &'static str {
        match self.mode {
            Mode::Review if self.accepted.is_empty() => {
                "\u{21B5} launch  Esc back  e edit JSON  PgUp/PgDn scroll"
            }
            Mode::Review => {
                "\u{21B5} launch  Esc back  e edit JSON  \u{2191}\u{2193} select  Space set  x clear  PgUp/PgDn scroll"
            }
            Mode::Json => "Ctrl+S review  \u{21B5} newline  Esc discard edits  Ctrl+C cancel",
            Mode::Field(index) => {
                let multiline = self
                    .accepted
                    .get(index)
                    .is_some_and(|spec| spec.kind == WorkflowInputKind::Text);
                if multiline {
                    "\u{21B5} apply  Alt+\u{21B5} newline  Esc back  Ctrl+C cancel"
                } else {
                    "\u{21B5} apply  Esc back  Ctrl+C cancel"
                }
            }
        }
    }
}

fn kind_hint(kind: WorkflowInputKind) -> &'static str {
    match kind {
        WorkflowInputKind::Text => "free text",
        WorkflowInputKind::Identifier => "single value",
        WorkflowInputKind::ToolList => "comma-separated tool names, or [] for none",
        WorkflowInputKind::Boolean => "true or false",
        WorkflowInputKind::Integer => "integer",
    }
}

fn parse_object(text: &str) -> Result<Map<String, Value>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err("Input must be a JSON object, for example {\"task\": \"...\"}".to_owned()),
        Err(error) => Err(format!("Invalid JSON: {error}")),
    }
}

fn check_kind(spec: &WorkflowInputKey, value: &Value) -> Result<(), String> {
    match spec.kind {
        WorkflowInputKind::Boolean => value
            .is_boolean()
            .then_some(())
            .ok_or_else(|| format!("{} must be true or false", spec.key)),
        WorkflowInputKind::Integer => value
            .is_i64()
            .then_some(())
            .ok_or_else(|| format!("{} must be an integer", spec.key)),
        WorkflowInputKind::Text => match value {
            Value::String(text) if !text.trim().is_empty() => Ok(()),
            _ => Err(format!("{} must be a nonempty string", spec.key)),
        },
        WorkflowInputKind::Identifier => match value {
            Value::String(text) if !text.trim().is_empty() && !text.contains(['\r', '\n']) => {
                Ok(())
            }
            _ => Err(format!(
                "{} must be a nonempty single-line string",
                spec.key
            )),
        },
        WorkflowInputKind::ToolList => {
            let names = match value {
                Value::Array(items) => items
                    .iter()
                    .map(|item| item.as_str().map(str::to_owned))
                    .collect::<Option<Vec<String>>>(),
                _ => None,
            };
            let Some(names) = names else {
                return Err(format!("{} must be an array of tool names", spec.key));
            };
            validate_tools(&names).map_err(|message| format!("{}: {message}", spec.key))
        }
    }
}

/// Empty text means no value. `[]` means an explicit empty list.
fn parse_tool_list(text: &str) -> Result<Option<Value>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let names = if text.starts_with('[') {
        serde_json::from_str::<Vec<String>>(text)
            .map_err(|error| format!("Tool list is not a JSON array of strings: {error}"))?
    } else {
        split_tools(text)
    };
    validate_tools(&names)?;
    Ok(Some(Value::Array(
        names.into_iter().map(Value::String).collect(),
    )))
}

/// Splits on commas and line breaks outside parentheses, so a rule such as
/// `run_command(a, b)` stays whole.
fn split_tools(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    for character in text.chars() {
        match character {
            '(' => {
                depth += 1;
                current.push(character);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                current.push(character);
            }
            ',' | '\n' if depth == 0 => {
                let name = current.trim();
                if !name.is_empty() {
                    names.push(name.to_owned());
                }
                current.clear();
            }
            _ => current.push(character),
        }
    }
    let name = current.trim();
    if !name.is_empty() {
        names.push(name.to_owned());
    }
    names
}

fn validate_tools(names: &[String]) -> Result<(), String> {
    for (index, name) in names.iter().enumerate() {
        if name == "workflow" {
            return Err("workflow is always available and cannot be listed".to_owned());
        }
        if !valid_tool_name(name) {
            return Err(format!(
                "{name:?} is not an exact tool name, optionally with a rule in parentheses such as run_command(rg)"
            ));
        }
        if names[..index].contains(name) {
            return Err(format!("{name} is listed twice"));
        }
    }
    Ok(())
}

/// Mirrors the pi-workflows rule `^[A-Za-z_][A-Za-z0-9_-]*(\([^()]+\))?$`.
fn valid_tool_name(name: &str) -> bool {
    let base = match name.find('(') {
        Some(open) => {
            let Some(rule) = name[open + 1..].strip_suffix(')') else {
                return false;
            };
            if rule.is_empty() || rule.contains(['(', ')']) {
                return false;
            }
            &name[..open]
        }
        None => name,
    };
    let mut characters = base.chars();
    match characters.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {}
        _ => return false,
    }
    characters
        .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-')
}

fn sanitize(text: &str, multiline: bool) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\r' | '\n' => {
                if character == '\r' && characters.peek() == Some(&'\n') {
                    characters.next();
                }
                cleaned.push(if multiline { '\n' } else { ' ' });
            }
            '\t' => cleaned.push_str("  "),
            character if character.is_control() => {}
            character => cleaned.push(character),
        }
    }
    cleaned
}

fn str_width(text: &str) -> usize {
    Span::raw(text).width()
}

fn clip(text: &str, max_width: usize) -> &str {
    let mut width = 0usize;
    for (index, character) in text.char_indices() {
        let next = width + str_width(&text[index..index + character.len_utf8()]);
        if next > max_width {
            return &text[..index];
        }
        width = next;
    }
    text
}

fn put(buf: &mut Buffer, area: Rect, row: u16, text: &str, style: Style) {
    if row >= area.height || area.width == 0 {
        return;
    }
    buf.set_string(area.x, area.y + row, clip(text, area.width as usize), style);
}

/// Break `text` at spaces into rows of at most `width` columns. Rows after the first keep the
/// indent of the first, and a word wider than a row is broken where the row ends.
fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = Vec::new();
    for line in text.split('\n') {
        let indent_len = line.len() - line.trim_start_matches(' ').len();
        let indent = &line[..indent_len.min(width.saturating_sub(1))];
        let mut row = indent.to_owned();
        let mut empty = true;
        for word in line[indent_len..].split(' ') {
            if !empty && str_width(&row) + 1 + str_width(word) > width {
                rows.push(std::mem::replace(&mut row, indent.to_owned()));
                empty = true;
            }
            if !empty {
                row.push(' ');
            }
            for character in word.chars() {
                let mut bytes = [0u8; 4];
                let character_width = str_width(character.encode_utf8(&mut bytes));
                if !empty && str_width(&row) + character_width > width {
                    rows.push(std::mem::replace(&mut row, indent.to_owned()));
                }
                row.push(character);
                empty = false;
            }
        }
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod launch_panel_tests {
    use super::*;

    fn drawn(editor: &WorkflowConfigEditor, width: u16, height: u16) -> Vec<String> {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        editor.render(area, &mut buf, &WorkflowConfigStyles::default());
        (0..height)
            .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect()
    }

    fn editor() -> WorkflowConfigEditor {
        let task = WorkflowInputKey::new("task", WorkflowInputKind::Text)
            .require()
            .describe("What the run should do, said in enough words to need a second row zzlast");
        WorkflowConfigEditor::new("alpha".to_string(), vec![task])
    }

    #[test]
    fn words_wrap_with_their_indent_and_long_words_are_broken() {
        assert_eq!(wrap_words("    one two three", 11), ["    one two", "    three"]);
        assert_eq!(wrap_words("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(wrap_words("", 10), [""]);
    }

    #[test]
    fn the_review_wraps_every_line_and_draws_no_title_or_keys() {
        let editor = editor();
        let rows = drawn(&editor, 36, 30);
        let text = rows.join("\n");
        // The end of the description and of the note are on the screen, not past its edge.
        assert!(text.contains("zzlast"), "{text}");
        assert!(text.contains("them."), "{text}");
        assert!(!text.contains("Launch"), "{text}");
        assert!(!text.contains("PgUp"), "{text}");
        assert!(!text.contains("Esc"), "{text}");
    }

    #[test]
    fn the_caller_gets_the_title_and_every_key() {
        let mut editor = editor();
        assert_eq!(editor.panel_title(), "Launch alpha \u{00B7} review the input");
        assert_eq!(
            editor.shortcut_labels(),
            [
                "\u{21B5} launch",
                "Esc back",
                "e edit JSON",
                "\u{2191}\u{2193} select",
                "Space set",
                "x clear",
                "PgUp/PgDn scroll",
            ]
        );
        editor.key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        assert_eq!(editor.panel_title(), "Launch alpha \u{00B7} set task (free text)");
        assert_eq!(
            editor.shortcut_labels(),
            ["\u{21B5} apply", "Alt+\u{21B5} newline", "Esc back", "Ctrl+C cancel"]
        );
    }
}

/// Soft-wraps `text` into rows of at most `width` columns. Each row is a byte range plus
/// whether it ends its logical line.
fn wrap_rows(text: &str, width: usize) -> Vec<(usize, usize, bool)> {
    let mut rows = Vec::new();
    let mut line_start = 0usize;
    for line in text.split('\n') {
        let mut row_start = line_start;
        let mut row_width = 0usize;
        for (index, character) in line.char_indices() {
            let at = line_start + index;
            let character_width = str_width(&text[at..at + character.len_utf8()]);
            if row_width + character_width > width && at > row_start {
                rows.push((row_start, at, false));
                row_start = at;
                row_width = 0;
            }
            row_width += character_width;
        }
        rows.push((row_start, line_start + line.len(), true));
        line_start += line.len() + 1;
    }
    rows
}

/// Multi-line text with a byte cursor that always sits on a character boundary.
#[derive(Debug, Clone, Default)]
struct TextBuffer {
    text: String,
    cursor: usize,
}

impl TextBuffer {
    fn from_text(text: String) -> Self {
        let cursor = text.len();
        Self { text, cursor }
    }

    fn insert(&mut self, text: &str) {
        self.text.insert_str(self.cursor, text);
        self.cursor += text.len();
    }

    fn previous_boundary(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next_boundary(&self) -> usize {
        self.text[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |character| self.cursor + character.len_utf8())
    }

    fn line_start(&self) -> usize {
        self.text[..self.cursor]
            .rfind('\n')
            .map_or(0, |index| index + 1)
    }

    fn line_end(&self) -> usize {
        self.text[self.cursor..]
            .find('\n')
            .map_or(self.text.len(), |index| self.cursor + index)
    }

    fn move_to(&mut self, cursor: usize) -> bool {
        let changed = cursor != self.cursor;
        self.cursor = cursor;
        changed
    }

    fn move_vertical(&mut self, down: bool) -> bool {
        let start = self.line_start();
        let column = self.text[start..self.cursor].chars().count();
        let target_start = if down {
            let end = self.line_end();
            if end == self.text.len() {
                return false;
            }
            end + 1
        } else {
            if start == 0 {
                return false;
            }
            self.text[..start - 1]
                .rfind('\n')
                .map_or(0, |index| index + 1)
        };
        let target_line = self.text[target_start..].split('\n').next().unwrap_or("");
        let offset = target_line
            .char_indices()
            .nth(column)
            .map_or(target_line.len(), |(index, _)| index);
        self.cursor = target_start + offset;
        true
    }

    /// Returns true when the text or cursor changed.
    fn handle_key(&mut self, key: &KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let command = key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
        match key.code {
            KeyCode::Char('a') if ctrl => self.move_to(self.line_start()),
            KeyCode::Char('e') if ctrl => self.move_to(self.line_end()),
            KeyCode::Char('u') if ctrl => {
                let start = self.line_start();
                if start == self.cursor {
                    return false;
                }
                self.text.replace_range(start..self.cursor, "");
                self.cursor = start;
                true
            }
            KeyCode::Char(character) if !command && !character.is_control() => {
                let mut encoded = [0u8; 4];
                self.insert(character.encode_utf8(&mut encoded));
                true
            }
            KeyCode::Backspace => {
                if self.cursor == 0 {
                    return false;
                }
                let previous = self.previous_boundary();
                self.text.replace_range(previous..self.cursor, "");
                self.cursor = previous;
                true
            }
            KeyCode::Delete => {
                let next = self.next_boundary();
                if next == self.cursor {
                    return false;
                }
                self.text.replace_range(self.cursor..next, "");
                true
            }
            KeyCode::Left => self.move_to(self.previous_boundary()),
            KeyCode::Right => self.move_to(self.next_boundary()),
            KeyCode::Home => self.move_to(self.line_start()),
            KeyCode::End => self.move_to(self.line_end()),
            KeyCode::Up => self.move_vertical(false),
            KeyCode::Down => self.move_vertical(true),
            _ => false,
        }
    }
}
