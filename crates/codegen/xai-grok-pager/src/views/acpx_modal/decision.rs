//! The F4 ACPX view of one pi-workflows decision gate: the resolved question, its choices, and the reply.
//!
//! The flow owns what the user sees and types. It never sends: a confirmed reply comes out as
//! `FlowOutcome::Send`, and the modal checks it against the live gate and hands it to a `GateAnswerer`. While the
//! flow is open it captures every key and paste, so no modal shortcut can fire while a reply is being typed.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthChar;

use crate::piw::gate::{DecisionRequest, PiwGate, TextInputSpec, text_input_spec};
use crate::render::line_utils::is_unsafe_display_char;
use crate::theme::Theme;
use crate::views::decision_editor::{
    DEFAULT_MAX_LENGTH, DEFAULT_MIN_LENGTH, DecisionEditor, DecisionEditorOutcome,
};
use crate::views::decision_view::decision_presentation_lines;

/// A confirmed reply, still to be checked against the live gate and sent.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SendRequest {
    /// The gate as the user saw it; the modal rejects the send when the live gate differs.
    pub gate: PiwGate,
    pub choice_key: String,
    pub label: String,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum FlowOutcome {
    Unchanged,
    Changed,
    Close,
    Send(SendRequest),
}

/// What a refresh found.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Update {
    Unchanged,
    Changed,
    /// A different question is now waiting on the run; the flow cannot follow it.
    Replaced(PiwGate),
}

enum Stage {
    Browse,
    Confirm { key: String },
    Edit { key: String, editor: DecisionEditor },
}

struct LineCache {
    width: usize,
    version: u64,
    lines: Vec<Line<'static>>,
}

pub(super) struct DecisionFlow {
    run_id: String,
    gate: PiwGate,
    request: DecisionRequest,
    /// Bumped whenever `request` changes, so cached rows never outlive the content they were built from.
    version: u64,
    cache: Option<LineCache>,
    selected: usize,
    scroll: usize,
    body_height: usize,
    stage: Stage,
    banner: Option<String>,
    stale: Option<String>,
    sending: bool,
    /// This question replaced one the user was in the middle of answering. Keys already on their way were meant
    /// for the old question, so nothing but Esc is taken until the user acknowledges the new one.
    held: bool,
}

impl DecisionFlow {
    pub(super) fn new(run_id: String, gate: PiwGate, request: DecisionRequest) -> Self {
        let stale = stale_message(&request);
        Self {
            run_id,
            gate,
            request,
            version: 0,
            cache: None,
            selected: 0,
            scroll: 0,
            body_height: 10,
            stage: Stage::Browse,
            banner: None,
            stale,
            sending: false,
            held: false,
        }
    }

    /// The flow for `gate`, which replaced the question `previous` was showing. A reply that was being typed or
    /// confirmed holds the new flow until Esc, so its remaining keys cannot choose or send anything here.
    pub(super) fn replacing(previous: &Self, gate: PiwGate, request: DecisionRequest) -> Self {
        let mut flow = Self::new(previous.run_id.clone(), gate, request);
        if previous.held || !matches!(previous.stage, Stage::Browse) {
            flow.held = true;
            flow.banner = Some(HELD_MESSAGE.to_string());
        }
        flow
    }

    pub(super) fn run_id(&self) -> &str {
        &self.run_id
    }

    pub(super) fn gate(&self) -> &PiwGate {
        &self.gate
    }

    pub(super) fn request(&self) -> &DecisionRequest {
        &self.request
    }

    pub(super) fn is_sending(&self) -> bool {
        self.sending
    }

    #[cfg(test)]
    fn stage_name(&self) -> &'static str {
        match self.stage {
            Stage::Browse => "browse",
            Stage::Confirm { .. } => "confirm",
            Stage::Edit { .. } => "edit",
        }
    }

    #[cfg(test)]
    fn banner(&self) -> Option<&str> {
        self.banner.as_deref()
    }

    /// The modal could not deliver the reply (or the server refused it): the flow takes input again and keeps
    /// whatever the user typed.
    pub(super) fn send_failed(&mut self, message: String) {
        self.sending = false;
        self.banner = Some(message);
    }

    /// Follow the live gate and request. The reply being typed survives updates that leave its choice intact.
    pub(super) fn update(&mut self, gate: Option<&PiwGate>, request: DecisionRequest) -> Update {
        let mut changed = false;
        match gate {
            None => {
                let message = "This question is no longer waiting.".to_string();
                changed |= self.stale.replace(message.clone()).as_deref() != Some(message.as_str());
            }
            Some(live)
                if (live.request_id != self.gate.request_id
                    || live.attempt_id != self.gate.attempt_id)
                    && !self.sending =>
            {
                return Update::Replaced(live.clone());
            }
            Some(live) => {
                if *live != self.gate && live.request_id == self.gate.request_id {
                    self.gate = live.clone();
                    changed = true;
                }
                let stale = stale_message(&request);
                if stale != self.stale {
                    self.stale = stale;
                    changed = true;
                }
            }
        }
        if request != self.request {
            self.request = request;
            self.version += 1;
            self.cache = None;
            changed = true;
        }
        if self.drop_stage_if_choice_gone() {
            changed = true;
        }
        if changed {
            Update::Changed
        } else {
            Update::Unchanged
        }
    }

    /// Back to browsing when the choice being confirmed or edited is no longer offered.
    fn drop_stage_if_choice_gone(&mut self) -> bool {
        let key = match &self.stage {
            Stage::Browse => return false,
            Stage::Confirm { key } | Stage::Edit { key, .. } => key.clone(),
        };
        if self.choice_is_offered(&key) {
            return false;
        }
        self.stage = Stage::Browse;
        self.banner = Some("That choice is no longer part of this question.".to_string());
        true
    }

    fn choice_is_offered(&self, key: &str) -> bool {
        if !self.gate.choices.iter().any(|c| c.key == key) {
            return false;
        }
        match &self.request {
            DecisionRequest::Ready(detail) => detail.declares(key),
            _ => true,
        }
    }

    /// Enter the confirm step (plain choice) or the editor (choice with a text input) for choice `index`.
    pub(super) fn begin_choice(&mut self, index: usize) {
        if self.held {
            return;
        }
        self.banner = None;
        if self.sending {
            return;
        }
        if let Some(message) = &self.stale {
            self.banner = Some(message.clone());
            return;
        }
        let Some(choice) = self.gate.choices.get(index).cloned() else {
            self.banner = Some(format!("There is no choice {}.", index + 1));
            return;
        };
        self.selected = index;
        if !self.choice_is_offered(&choice.key) {
            self.banner = Some("That choice is not part of this question.".to_string());
            return;
        }
        let Some(input_name) = choice.text_input.clone() else {
            self.stage = Stage::Confirm { key: choice.key };
            return;
        };
        // The prompt and bounds come from the request itself, so the editor waits for it.
        let spec = match &self.request {
            DecisionRequest::Ready(detail) => text_input_spec(&detail.choices, &choice.key),
            DecisionRequest::Pending => {
                self.banner = Some(
                    "The question is still loading; choose again when it appears.".to_string(),
                );
                return;
            }
            _ => None,
        }
        .unwrap_or(TextInputSpec {
            name: input_name,
            prompt: None,
            min_length: None,
            max_length: None,
        });
        let prompt = spec
            .prompt
            .unwrap_or_else(|| format!("Enter {}", spec.name));
        let min = spec.min_length.unwrap_or(DEFAULT_MIN_LENGTH);
        let max = spec.max_length.unwrap_or(DEFAULT_MAX_LENGTH);
        match DecisionEditor::new(&prompt, min, max) {
            Ok(editor) => {
                self.stage = Stage::Edit {
                    key: choice.key,
                    editor,
                };
            }
            Err(message) => self.banner = Some(message),
        }
    }

    pub(super) fn handle_key(&mut self, key: &KeyEvent) -> FlowOutcome {
        if key.kind == KeyEventKind::Release {
            return FlowOutcome::Unchanged;
        }
        if self.held {
            if key.code != KeyCode::Esc {
                return FlowOutcome::Unchanged;
            }
            self.held = false;
            self.banner = None;
            return FlowOutcome::Changed;
        }
        if self.sending {
            return if key.code == KeyCode::Esc {
                FlowOutcome::Close
            } else {
                FlowOutcome::Unchanged
            };
        }
        match std::mem::replace(&mut self.stage, Stage::Browse) {
            Stage::Edit {
                key: choice_key,
                mut editor,
            } => {
                self.banner = None;
                match editor.handle_key(*key) {
                    DecisionEditorOutcome::Cancelled => FlowOutcome::Changed,
                    DecisionEditorOutcome::Confirmed(text) => {
                        self.stage = Stage::Edit {
                            key: choice_key.clone(),
                            editor,
                        };
                        self.submit(choice_key, Some(text))
                    }
                    DecisionEditorOutcome::Changed => {
                        self.stage = Stage::Edit {
                            key: choice_key,
                            editor,
                        };
                        FlowOutcome::Changed
                    }
                    // The editor owns the keyboard: an unhandled key is swallowed, never a shortcut.
                    DecisionEditorOutcome::Ignored => {
                        self.stage = Stage::Edit {
                            key: choice_key,
                            editor,
                        };
                        FlowOutcome::Unchanged
                    }
                }
            }
            Stage::Confirm { key: choice_key } => match key.code {
                // A held Enter that opened this step must not also send it.
                KeyCode::Enter if key.kind == KeyEventKind::Press => {
                    self.stage = Stage::Confirm {
                        key: choice_key.clone(),
                    };
                    self.submit(choice_key, None)
                }
                KeyCode::Esc | KeyCode::Backspace => FlowOutcome::Changed,
                _ => {
                    self.stage = Stage::Confirm { key: choice_key };
                    FlowOutcome::Unchanged
                }
            },
            Stage::Browse => self.handle_browse_key(key),
        }
    }

    fn handle_browse_key(&mut self, key: &KeyEvent) -> FlowOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let count = self.gate.choices.len();
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => FlowOutcome::Close,
            KeyCode::Char('c') if ctrl => FlowOutcome::Close,
            KeyCode::Char(ch @ '1'..='9') if !ctrl => {
                self.begin_choice(ch as usize - '1' as usize);
                FlowOutcome::Changed
            }
            KeyCode::Enter => {
                self.begin_choice(self.selected);
                FlowOutcome::Changed
            }
            KeyCode::Tab | KeyCode::Down | KeyCode::Char('j') | KeyCode::Right | KeyCode::Char('l')
                if count > 0 =>
            {
                self.selected = (self.selected + 1) % count;
                FlowOutcome::Changed
            }
            KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') | KeyCode::Left | KeyCode::Char('h')
                if count > 0 =>
            {
                self.selected = (self.selected + count - 1) % count;
                FlowOutcome::Changed
            }
            KeyCode::Down | KeyCode::Char('j') => self.scroll_by(1),
            KeyCode::Up | KeyCode::Char('k') => self.scroll_by(-1),
            KeyCode::Char('d') if ctrl => self.scroll_by((self.body_height / 2).max(1) as isize),
            KeyCode::Char('u') if ctrl => self.scroll_by(-((self.body_height / 2).max(1) as isize)),
            KeyCode::PageDown => self.scroll_by(self.body_height.max(1) as isize),
            KeyCode::PageUp => self.scroll_by(-(self.body_height.max(1) as isize)),
            KeyCode::Home | KeyCode::Char('g') => self.scroll_to(0),
            KeyCode::End | KeyCode::Char('G') => self.scroll_to(usize::MAX),
            _ => FlowOutcome::Unchanged,
        }
    }

    /// Pasted text goes to the editor only; everywhere else it is swallowed, never run as keys.
    pub(super) fn handle_paste(&mut self, text: &str) -> FlowOutcome {
        match &mut self.stage {
            Stage::Edit { editor, .. } if !self.sending => match editor.handle_paste(text) {
                DecisionEditorOutcome::Changed => {
                    self.banner = None;
                    FlowOutcome::Changed
                }
                _ => FlowOutcome::Unchanged,
            },
            _ => FlowOutcome::Unchanged,
        }
    }

    pub(super) fn scroll_by(&mut self, delta: isize) -> FlowOutcome {
        let next = if delta >= 0 {
            self.scroll.saturating_add(delta as usize)
        } else {
            self.scroll.saturating_sub(delta.unsigned_abs())
        };
        self.scroll_to(next)
    }

    fn scroll_to(&mut self, target: usize) -> FlowOutcome {
        // Clamped against the real height at render time; here only to learn whether anything moves.
        let max = self.cache.as_ref().map_or(usize::MAX, |c| {
            c.lines.len().saturating_sub(self.body_height.max(1))
        });
        let next = target.min(max);
        if next == self.scroll {
            FlowOutcome::Unchanged
        } else {
            self.scroll = next;
            FlowOutcome::Changed
        }
    }

    fn submit(&mut self, choice_key: String, text: Option<String>) -> FlowOutcome {
        if let Some(message) = &self.stale {
            self.banner = Some(message.clone());
            return FlowOutcome::Changed;
        }
        if !self.choice_is_offered(&choice_key) {
            self.stage = Stage::Browse;
            self.banner = Some("That choice is no longer part of this question.".to_string());
            return FlowOutcome::Changed;
        }
        let label = self
            .gate
            .choices
            .iter()
            .find(|c| c.key == choice_key)
            .map_or_else(|| choice_key.clone(), |c| c.label.clone());
        self.sending = true;
        self.banner = None;
        FlowOutcome::Send(SendRequest {
            gate: self.gate.clone(),
            choice_key,
            label,
            text,
        })
    }

    pub(super) fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        if area.width < 8 || area.height < 4 {
            return;
        }
        let width = usize::from(area.width);
        let blank = Style::default().fg(theme.text_primary).bg(theme.bg_base);
        for y in area.y..area.y + area.height {
            buf.set_stringn(area.x, y, " ".repeat(width), width, blank);
        }

        let dim = Style::default().fg(theme.gray_dim);
        let warn = Style::default()
            .fg(theme.warning)
            .add_modifier(Modifier::BOLD);

        // Footer: the numbered choices, a banner and the key guidance.
        let mut footer = self.choice_strip(width, theme);
        if self.sending {
            footer.push(Line::from(Span::styled("Sending the reply…", warn)));
        } else if let Some(message) = self.stale.as_ref().or(self.banner.as_ref()) {
            for row in wrap(&clean(message), width) {
                footer.push(Line::from(Span::styled(row, warn)));
            }
        }
        // Key guidance lives in the modal's footer bar; repeating it here stacked two hint rows.

        // Panel above the footer for the confirm step or the editor.
        let max_panel = (usize::from(area.height) / 2).max(3);
        let (panel, _) = self.panel_lines(width, max_panel, theme);

        let reserved = 1 + footer.len() + panel.len();
        let body_height = usize::from(area.height).saturating_sub(reserved).max(1);
        self.body_height = body_height;

        let lines = self.body_lines(width, theme);
        let max_scroll = lines.len().saturating_sub(body_height);
        self.scroll = self.scroll.min(max_scroll);

        let question = clean(&self.gate.question);
        let title = if question.is_empty() {
            format!("Gate · {}", clean(&self.gate.node_id))
        } else {
            format!("Gate · {} — {question}", clean(&self.gate.node_id))
        };
        let position = if lines.len() > body_height {
            format!(
                "  {}-{} of {}",
                self.scroll + 1,
                (self.scroll + body_height).min(lines.len()),
                lines.len()
            )
        } else {
            String::new()
        };
        let header = Line::from(vec![
            Span::styled(
                title,
                Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(position, dim),
        ]);
        buf.set_line(area.x, area.y, &header, area.width);

        let mut y = area.y + 1;
        for line in lines.iter().skip(self.scroll).take(body_height) {
            buf.set_line(area.x, y, line, area.width);
            y += 1;
        }

        let bottom = area.y + area.height;
        let mut y = bottom
            .saturating_sub((footer.len() + panel.len()) as u16)
            .max(area.y + 1);
        for line in panel.iter().chain(footer.iter()) {
            if y >= bottom {
                break;
            }
            buf.set_line(area.x, y, line, area.width);
            y += 1;
        }
    }

    fn body_lines(&mut self, width: usize, theme: &Theme) -> Vec<Line<'static>> {
        let fresh = self
            .cache
            .as_ref()
            .is_some_and(|c| c.width == width && c.version == self.version);
        if !fresh {
            let lines = match &self.request {
                DecisionRequest::Ready(detail) => {
                    decision_presentation_lines(&detail.presentation, width, theme)
                }
                DecisionRequest::Pending => {
                    vec![note("Loading the question…", theme)]
                }
                DecisionRequest::Stale(message) | DecisionRequest::Unavailable(message) => {
                    let mut lines = vec![note(&clean(message), theme)];
                    lines.extend(self.fallback_question(width, theme));
                    lines
                }
            };
            self.cache = Some(LineCache {
                width,
                version: self.version,
                lines,
            });
        }
        self.cache
            .as_ref()
            .map(|c| c.lines.clone())
            .unwrap_or_default()
    }

    /// The question text the gate itself carries, for when the full request cannot be shown.
    fn fallback_question(&self, width: usize, theme: &Theme) -> Vec<Line<'static>> {
        let style = Style::default()
            .fg(theme.text_primary)
            .add_modifier(Modifier::BOLD);
        let mut lines = vec![Line::default()];
        for row in wrap(&clean(&self.gate.question), width) {
            lines.push(Line::from(Span::styled(row, style)));
        }
        lines
    }

    fn choice_strip(&self, width: usize, theme: &Theme) -> Vec<Line<'static>> {
        if self.gate.choices.is_empty() {
            return Vec::new();
        }
        let dim = Style::default().fg(theme.gray_dim);
        let heading = format!(
            "── Choose (↑/↓ or 1-{}, Enter) ",
            self.gate.choices.len().min(9)
        );
        let pad = width.saturating_sub(display_width(&heading));
        let mut lines: Vec<Line<'static>> = vec![Line::from(Span::styled(
            format!("{heading}{}", "─".repeat(pad)),
            dim,
        ))];
        let plain = Style::default().fg(theme.text_primary);
        let picked = plain.add_modifier(Modifier::REVERSED | Modifier::BOLD);
        for (index, choice) in self.gate.choices.iter().enumerate() {
            let mark = if choice.text_input.is_some() {
                " ✎"
            } else {
                ""
            };
            let arrow = if index == self.selected { "▸" } else { " " };
            let prefix = format!("{arrow} {}. [{}] ", index + 1, clean(&choice.key));
            let label = format!("{}{mark}", clean(&choice.label));
            let style = if index == self.selected { picked } else { plain };
            let indent = " ".repeat(display_width(&prefix));
            let avail = width.saturating_sub(display_width(&prefix)).max(12);
            for (row_idx, chunk) in wrap(&label, avail).into_iter().enumerate() {
                let text = if row_idx == 0 {
                    format!("{prefix}{chunk}")
                } else {
                    format!("{indent}{chunk}")
                };
                lines.push(Line::from(Span::styled(text, style)));
            }
        }
        lines
    }

    /// Rows for the current stage, last rows kept when they do not fit, and where the cursor is within them.
    fn panel_lines(
        &self,
        width: usize,
        max_rows: usize,
        theme: &Theme,
    ) -> (Vec<Line<'static>>, Option<usize>) {
        let dim = Style::default().fg(theme.gray_dim);
        match &self.stage {
            Stage::Browse => (Vec::new(), None),
            Stage::Confirm { key } => {
                let label = self
                    .gate
                    .choices
                    .iter()
                    .find(|c| &c.key == key)
                    .map_or_else(|| key.clone(), |c| clean(&c.label));
                let mut lines = Vec::new();
                for row in wrap(&format!("Send “{label}”?"), width) {
                    lines.push(Line::from(Span::styled(
                        row,
                        Style::default()
                            .fg(theme.text_primary)
                            .add_modifier(Modifier::BOLD),
                    )));
                }
                lines.push(Line::from(Span::styled("Enter send · Esc back", dim)));
                (lines, None)
            }
            Stage::Edit { editor, .. } => {
                let all = editor.render(width.min(usize::from(u16::MAX)) as u16);
                if all.len() <= max_rows {
                    return (all, editor.cursor_line(width as u16));
                }
                let start = match editor.cursor_line(width as u16) {
                    Some(cursor) => cursor
                        .saturating_sub(max_rows.saturating_sub(3))
                        .min(all.len() - max_rows),
                    None => all.len() - max_rows,
                };
                let cursor = editor
                    .cursor_line(width as u16)
                    .map(|c| c.saturating_sub(start));
                (all[start..start + max_rows].to_vec(), cursor)
            }
        }
    }
}

const HELD_MESSAGE: &str =
    "The question changed while you were replying. Nothing was sent. Press Esc to answer the new question.";

fn stale_message(request: &DecisionRequest) -> Option<String> {
    match request {
        DecisionRequest::Stale(message) => Some(message.clone()),
        _ => None,
    }
}

fn note(text: &str, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        text.to_string(),
        Style::default().fg(theme.gray_dim),
    ))
}

/// Server text is painted straight into the buffer: no controls, no bidi tricks, one line.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
        .filter(|c| !c.is_control() && !is_unsafe_display_char(*c))
        .collect()
}

fn display_width(text: &str) -> usize {
    text.chars()
        .map(|c| UnicodeWidthChar::width(c).unwrap_or(0))
        .sum()
}

/// Greedy wrap at `width` columns; words longer than a row are cut.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = Vec::new();
    let mut row = String::new();
    let mut used = 0usize;
    for word in text.split_whitespace() {
        let word_width = display_width(word);
        if used > 0 && used + 1 + word_width <= width {
            row.push(' ');
            row.push_str(word);
            used += 1 + word_width;
            continue;
        }
        if used > 0 {
            rows.push(std::mem::take(&mut row));
            used = 0;
        }
        for ch in word.chars() {
            let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + ch_width > width && used > 0 {
                rows.push(std::mem::take(&mut row));
                used = 0;
            }
            row.push(ch);
            used += ch_width;
        }
    }
    if !row.is_empty() || rows.is_empty() {
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::piw::gate::{DecisionDetail, GateKind, PiwGateChoice};
    use serde_json::json;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn gate(request_id: &str) -> PiwGate {
        PiwGate {
            run_id: "run-1".to_string(),
            node_id: "gate".to_string(),
            attempt_id: "gate#1".to_string(),
            session_id: "sess-1".to_string(),
            kind: GateKind::Decision,
            request_id: request_id.to_string(),
            revision: 1,
            question: "Deploy?".to_string(),
            choices: vec![
                PiwGateChoice {
                    key: "approve".to_string(),
                    label: "Approve".to_string(),
                    text_input: None,
                },
                PiwGateChoice {
                    key: "rework".to_string(),
                    label: "Request changes".to_string(),
                    text_input: Some("reason".to_string()),
                },
            ],
        }
    }

    fn ready(summary: &str) -> DecisionRequest {
        DecisionRequest::Ready(DecisionDetail {
            presentation: json!({
                "schema": "pi-workflows.decision-presentation.v1",
                "summary": summary,
                "blocks": [],
            }),
            choices: json!({
                "approve": { "label": "Approve" },
                "rework": {
                    "label": "Request changes",
                    "input": { "kind": "text", "name": "reason", "prompt": "Why?", "minLength": 3, "maxLength": 20 }
                },
            }),
        })
    }

    fn flow() -> DecisionFlow {
        DecisionFlow::new("run-1".to_string(), gate("req-1"), ready("Ship it?"))
    }

    fn type_text(flow: &mut DecisionFlow, text: &str) {
        for ch in text.chars() {
            flow.handle_key(&key(KeyCode::Char(ch)));
        }
    }

    #[test]
    fn number_on_a_text_choice_opens_the_editor_with_server_metadata_and_captures_shortcuts() {
        let mut flow = flow();
        flow.handle_key(&key(KeyCode::Char('2')));
        assert_eq!(flow.stage_name(), "edit");
        // Digits, q and j are text now, not choices, close or scroll.
        type_text(&mut flow, "q1j");
        assert_eq!(flow.stage_name(), "edit");
        assert_eq!(flow.handle_paste(" ok"), FlowOutcome::Changed);

        // Too short for the server's minimum of 3? "q1j ok" is 6, so it reviews.
        flow.handle_key(&key(KeyCode::Enter));
        let outcome = flow.handle_key(&key(KeyCode::Enter));
        let FlowOutcome::Send(request) = outcome else {
            panic!("expected a send, got {outcome:?}");
        };
        assert_eq!(request.choice_key, "rework");
        assert_eq!(request.text.as_deref(), Some("q1j ok"));
        assert!(flow.is_sending());
    }

    #[test]
    fn editor_enforces_the_declared_bounds_before_anything_is_sent() {
        let mut flow = flow();
        flow.handle_key(&key(KeyCode::Enter)); // selected 0: Approve -> confirm
        assert_eq!(flow.stage_name(), "confirm");
        flow.handle_key(&key(KeyCode::Esc));
        assert_eq!(flow.stage_name(), "browse");

        flow.handle_key(&key(KeyCode::Char('2')));
        type_text(&mut flow, "ab"); // below the minimum of 3
        assert_eq!(flow.handle_key(&key(KeyCode::Enter)), FlowOutcome::Changed);
        assert_eq!(flow.handle_key(&key(KeyCode::Enter)), FlowOutcome::Changed);
        assert!(!flow.is_sending());
        type_text(&mut flow, &"x".repeat(30)); // above the maximum of 20
        flow.handle_key(&key(KeyCode::Enter));
        assert!(!flow.is_sending());
    }

    #[test]
    fn plain_choice_needs_a_confirm_and_sends_once() {
        let mut flow = flow();
        flow.handle_key(&key(KeyCode::Char('1')));
        assert_eq!(flow.stage_name(), "confirm");
        // Paste never confirms or types into a confirm step.
        assert_eq!(flow.handle_paste("\n\n"), FlowOutcome::Unchanged);
        let first = flow.handle_key(&key(KeyCode::Enter));
        assert!(matches!(first, FlowOutcome::Send(_)));
        // Further keys while sending cannot send again.
        assert_eq!(
            flow.handle_key(&key(KeyCode::Enter)),
            FlowOutcome::Unchanged
        );
        assert_eq!(flow.handle_key(&key(KeyCode::Esc)), FlowOutcome::Close);
    }

    #[test]
    fn refusal_returns_to_the_flow_keeping_the_typed_reply() {
        let mut flow = flow();
        flow.handle_key(&key(KeyCode::Char('2')));
        type_text(&mut flow, "needs work");
        flow.handle_key(&key(KeyCode::Enter));
        assert!(matches!(
            flow.handle_key(&key(KeyCode::Enter)),
            FlowOutcome::Send(_)
        ));
        flow.send_failed("The server refused.".to_string());
        assert!(!flow.is_sending());
        assert_eq!(flow.banner(), Some("The server refused."));
        assert_eq!(flow.stage_name(), "edit");
    }

    #[test]
    fn a_changed_or_missing_request_is_rejected_and_a_second_gate_replaces_the_flow() {
        let mut flow = flow();
        flow.handle_key(&key(KeyCode::Char('1')));

        // The run's gate went away (answered elsewhere): sending is refused.
        assert_eq!(flow.update(None, ready("Ship it?")), Update::Changed);
        flow.handle_key(&key(KeyCode::Enter));
        assert!(!flow.is_sending());
        assert!(flow.banner().is_some_and(|b| b.contains("no longer")));

        // The same request comes back: sending works again.
        assert_eq!(
            flow.update(Some(&gate("req-1")), ready("Ship it?")),
            Update::Changed
        );
        assert!(matches!(
            flow.handle_key(&key(KeyCode::Enter)),
            FlowOutcome::Send(_)
        ));

        // A different request on the run is observable as a replacement.
        let mut fresh = DecisionFlow::new("run-1".to_string(), gate("req-1"), ready("Ship it?"));
        assert_eq!(
            fresh.update(Some(&gate("req-2")), ready("Second question")),
            Update::Replaced(gate("req-2"))
        );
    }

    #[test]
    fn a_question_that_replaces_a_reply_in_progress_takes_nothing_until_esc() {
        let mut old = flow();
        old.handle_key(&key(KeyCode::Char('2')));
        type_text(&mut old, "fix ");
        let mut next =
            DecisionFlow::replacing(&old, gate("req-2"), ready("Second question"));
        // The rest of the reply, "1" and Enter included, must not choose or confirm anything.
        type_text(&mut next, "1");
        assert_eq!(next.handle_key(&key(KeyCode::Enter)), FlowOutcome::Unchanged);
        assert_eq!(next.handle_key(&key(KeyCode::Enter)), FlowOutcome::Unchanged);
        assert_eq!(next.stage_name(), "browse");
        assert!(!next.is_sending());

        assert_eq!(next.handle_key(&key(KeyCode::Esc)), FlowOutcome::Changed);
        next.handle_key(&key(KeyCode::Char('1')));
        assert_eq!(next.stage_name(), "confirm");

        // Someone only reading is not held.
        let mut browsing = DecisionFlow::replacing(&flow(), gate("req-2"), ready("Second"));
        browsing.handle_key(&key(KeyCode::Char('1')));
        assert_eq!(browsing.stage_name(), "confirm");
    }

    #[test]
    fn a_held_enter_does_not_send_a_plain_choice() {
        let mut flow = flow();
        flow.handle_key(&key(KeyCode::Char('1')));
        let repeat =
            KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, KeyEventKind::Repeat);
        assert_eq!(flow.handle_key(&repeat), FlowOutcome::Unchanged);
        assert!(!flow.is_sending());
    }

    #[test]
    fn a_choice_that_disappears_drops_the_editor_instead_of_sending_it() {
        let mut flow = flow();
        flow.handle_key(&key(KeyCode::Char('2')));
        type_text(&mut flow, "abc");
        let mut live = gate("req-1");
        live.choices.pop();
        assert_eq!(flow.update(Some(&live), ready("Ship it?")), Update::Changed);
        assert_eq!(flow.stage_name(), "browse");
        assert!(flow.banner().is_some());
    }

    #[test]
    fn updated_content_replaces_cached_rows() {
        let theme = Theme::current();
        let mut flow = flow();
        let area = Rect::new(0, 0, 60, 20);
        let mut buf = Buffer::empty(area);
        flow.render(&mut buf, area, &theme);
        let before = text(&buf);
        assert!(before.contains("Ship it?"), "{before}");

        flow.update(Some(&gate("req-1")), ready("Rolled back instead"));
        let mut buf = Buffer::empty(area);
        flow.render(&mut buf, area, &theme);
        let after = text(&buf);
        assert!(after.contains("Rolled back instead"), "{after}");
        assert!(!after.contains("Ship it?"), "{after}");
    }

    #[test]
    fn unresolved_request_shows_loading_and_blocks_the_editor_until_ready() {
        let theme = Theme::current();
        let mut flow =
            DecisionFlow::new("run-1".to_string(), gate("req-1"), DecisionRequest::Pending);
        flow.handle_key(&key(KeyCode::Char('2')));
        assert_eq!(flow.stage_name(), "browse");
        assert!(flow.banner().is_some_and(|b| b.contains("loading")));

        let area = Rect::new(0, 0, 50, 12);
        let mut buf = Buffer::empty(area);
        flow.render(&mut buf, area, &theme);
        assert!(text(&buf).contains("Loading the question"));

        flow.update(Some(&gate("req-1")), ready("Ship it?"));
        flow.handle_key(&key(KeyCode::Char('2')));
        assert_eq!(flow.stage_name(), "edit");
    }

    fn text(buf: &Buffer) -> String {
        let area = buf.area;
        (area.y..area.y + area.height)
            .map(|y| {
                (area.x..area.x + area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
