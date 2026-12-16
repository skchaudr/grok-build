//! A local text editor for the text input of a selected decision choice.
//!
//! The editor owns only the text, the cursor and the edit/review phase. The integrator owns keyboard and paste
//! routing, request and choice identity, stale decisions and sending the response: it feeds key events and pasted
//! strings in, draws the lines `render` returns and acts on the `DecisionEditorOutcome`. On
//! `DecisionEditorOutcome::Confirmed(text)` the text goes into `GateAnswer::Choice { index, text: Some(text) }`
//! unchanged; whitespace is preserved.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// The server's default bounds for a text input (`textInput` in human-decision.ts).
pub const DEFAULT_MIN_LENGTH: usize = 1;
pub const DEFAULT_MAX_LENGTH: usize = 4_000;

const GUTTER: &str = "│ ";
const GUTTER_WIDTH: usize = 2;
const TAB_DISPLAY: &str = "    ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionEditorPhase {
    /// Keys edit the text.
    Editing,
    /// The text is valid and shown read-only, waiting for confirm, edit or cancel.
    Review,
}

/// What a key, a paste or an explicit action did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecisionEditorOutcome {
    /// Not consumed; the integrator may handle the event itself.
    Ignored,
    /// Consumed; redraw.
    Changed,
    /// The user confirmed this text. The editor does not send it.
    Confirmed(String),
    /// The user cancelled; discard the editor.
    Cancelled,
}

/// Editor state for one text input. Lengths are UTF-16 code units, as the server counts them.
#[derive(Debug, Clone)]
pub struct DecisionEditor {
    prompt: String,
    min_length: usize,
    max_length: usize,
    text: String,
    /// Byte offset into `text`, always on a char boundary.
    cursor: usize,
    phase: DecisionEditorPhase,
    error: Option<String>,
}

impl DecisionEditor {
    /// Err when the prompt is blank or the bounds are not ones the server would declare.
    pub fn new(prompt: &str, min_length: usize, max_length: usize) -> Result<Self, String> {
        if prompt.trim().is_empty() {
            return Err("A text input needs a non-empty prompt.".to_string());
        }
        if max_length < 1 || max_length < min_length {
            return Err(format!(
                "A text input's maximum length must be at least 1 and at least its minimum (got {min_length} through {max_length})."
            ));
        }
        Ok(Self {
            prompt: prompt.to_string(),
            min_length,
            max_length,
            text: String::new(),
            cursor: 0,
            phase: DecisionEditorPhase::Editing,
            error: None,
        })
    }

    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn phase(&self) -> DecisionEditorPhase {
        self.phase
    }

    /// The message from the last failed review, until the next edit.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The text's length as the server measures it (JavaScript `String.length`).
    pub fn utf16_len(&self) -> usize {
        self.text.encode_utf16().count()
    }

    /// Ok when the text may be sent: not all blank (gate.rs rejects that) and within the declared bounds.
    pub fn validate(&self) -> Result<(), String> {
        if self.text.trim().is_empty() {
            return Err("The reply cannot be blank.".to_string());
        }
        let len = self.utf16_len();
        if len < self.min_length {
            return Err(format!(
                "The reply needs at least {} characters (it has {len}).",
                self.min_length
            ));
        }
        if len > self.max_length {
            return Err(format!(
                "The reply has {len} characters; the limit is {}.",
                self.max_length
            ));
        }
        Ok(())
    }

    /// Route one key event. Every printable character is inserted literally while editing, so the integrator
    /// must not treat characters as shortcuts while the editor is open.
    pub fn handle_key(&mut self, key: KeyEvent) -> DecisionEditorOutcome {
        if key.kind == KeyEventKind::Release {
            return DecisionEditorOutcome::Ignored;
        }
        match self.phase {
            DecisionEditorPhase::Editing => self.handle_edit_key(key),
            DecisionEditorPhase::Review => self.handle_review_key(key),
        }
    }

    /// Insert pasted text at the cursor. Newlines and tabs are kept; other control characters are dropped.
    pub fn handle_paste(&mut self, pasted: &str) -> DecisionEditorOutcome {
        if self.phase != DecisionEditorPhase::Editing {
            return DecisionEditorOutcome::Ignored;
        }
        let cleaned: String = pasted
            .replace("\r\n", "\n")
            .chars()
            .map(|c| if c == '\r' { '\n' } else { c })
            .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
            .collect();
        if cleaned.is_empty() {
            return DecisionEditorOutcome::Ignored;
        }
        self.insert_str(&cleaned);
        DecisionEditorOutcome::Changed
    }

    /// Move to review when the text is valid; otherwise stay in editing with `error` set.
    pub fn review(&mut self) -> DecisionEditorOutcome {
        match self.validate() {
            Ok(()) => {
                self.error = None;
                self.phase = DecisionEditorPhase::Review;
            }
            Err(message) => {
                self.error = Some(message);
                self.phase = DecisionEditorPhase::Editing;
            }
        }
        DecisionEditorOutcome::Changed
    }

    /// Return from review to editing, keeping the text.
    pub fn edit(&mut self) -> DecisionEditorOutcome {
        self.phase = DecisionEditorPhase::Editing;
        DecisionEditorOutcome::Changed
    }

    /// Confirm the reviewed text. Outside review, or with invalid text, this reviews instead.
    pub fn confirm(&mut self) -> DecisionEditorOutcome {
        if self.phase != DecisionEditorPhase::Review || self.validate().is_err() {
            return self.review();
        }
        DecisionEditorOutcome::Confirmed(self.text.clone())
    }

    pub fn cancel(&mut self) -> DecisionEditorOutcome {
        DecisionEditorOutcome::Cancelled
    }

    /// The editor as lines no wider than `width`: prompt, text, length and key hints.
    pub fn render(&self, width: u16) -> Vec<Line<'static>> {
        self.layout(width).0
    }

    /// The index in `render(width)` of the line holding the cursor, for scrolling. None in review.
    pub fn cursor_line(&self, width: u16) -> Option<usize> {
        self.layout(width).1
    }

    fn handle_edit_key(&mut self, key: KeyEvent) -> DecisionEditorOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let ctrl_only = ctrl && !alt;
        match key.code {
            KeyCode::Esc => return self.cancel(),
            KeyCode::Char('c') if ctrl_only => return self.cancel(),
            KeyCode::Enter
                if key
                    .modifiers
                    .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) =>
            {
                self.insert_str("\n")
            }
            KeyCode::Enter => return self.review(),
            KeyCode::Char('j') if ctrl_only => self.insert_str("\n"),
            KeyCode::Char('a') if ctrl_only => self.cursor = self.line_start(),
            KeyCode::Char('e') if ctrl_only => self.cursor = self.line_end(),
            KeyCode::Char('h') if ctrl_only => self.delete_back(),
            KeyCode::Char('w') if ctrl_only => self.delete_word_back(),
            KeyCode::Char('u') if ctrl_only => {
                let start = self.line_start();
                self.delete_range(start, self.cursor);
            }
            KeyCode::Char('k') if ctrl_only => {
                let end = self.line_end();
                self.delete_range(self.cursor, end);
            }
            // Plain or shifted characters, and AltGr ones (reported as Ctrl+Alt), are text.
            KeyCode::Char(c) if ctrl == alt && !c.is_control() => {
                let mut buf = [0u8; 4];
                self.insert_str(c.encode_utf8(&mut buf));
            }
            KeyCode::Backspace => self.delete_back(),
            KeyCode::Delete => {
                let end = self.next_boundary();
                self.delete_range(self.cursor, end);
            }
            KeyCode::Left => self.cursor = self.prev_boundary(),
            KeyCode::Right => self.cursor = self.next_boundary(),
            KeyCode::Up => self.move_vertical(true),
            KeyCode::Down => self.move_vertical(false),
            KeyCode::Home => self.cursor = self.line_start(),
            KeyCode::End => self.cursor = self.line_end(),
            _ => return DecisionEditorOutcome::Ignored,
        }
        DecisionEditorOutcome::Changed
    }

    fn handle_review_key(&mut self, key: KeyEvent) -> DecisionEditorOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Enter => self.confirm(),
            KeyCode::Char('c') if ctrl => self.cancel(),
            KeyCode::Esc | KeyCode::Char('e') => self.edit(),
            _ => DecisionEditorOutcome::Ignored,
        }
    }

    fn insert_str(&mut self, s: &str) {
        self.text.insert_str(self.cursor, s);
        self.cursor += s.len();
        self.error = None;
    }

    fn delete_range(&mut self, start: usize, end: usize) {
        if start < end {
            self.text.replace_range(start..end, "");
            self.cursor = start;
            self.error = None;
        }
    }

    fn delete_back(&mut self) {
        let start = self.prev_boundary();
        self.delete_range(start, self.cursor);
    }

    fn delete_word_back(&mut self) {
        let word_end = self.text[..self.cursor].trim_end();
        let start = word_end
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(i, c)| i + c.len_utf8());
        self.delete_range(start, self.cursor);
    }

    /// The start of the grapheme before the cursor.
    fn prev_boundary(&self) -> usize {
        self.text[..self.cursor]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    /// The end of the grapheme at the cursor.
    fn next_boundary(&self) -> usize {
        self.text[self.cursor..]
            .graphemes(true)
            .next()
            .map_or(self.cursor, |g| self.cursor + g.len())
    }

    fn line_start(&self) -> usize {
        self.text[..self.cursor].rfind('\n').map_or(0, |i| i + 1)
    }

    fn line_end(&self) -> usize {
        self.text[self.cursor..]
            .find('\n')
            .map_or(self.text.len(), |i| self.cursor + i)
    }

    /// Move to the same display column on the previous or next logical line.
    fn move_vertical(&mut self, up: bool) {
        let line_start = self.line_start();
        let column = text_width(&self.text[line_start..self.cursor]);
        let (start, end) = if up {
            if line_start == 0 {
                return;
            }
            let end = line_start - 1;
            (self.text[..end].rfind('\n').map_or(0, |i| i + 1), end)
        } else {
            let line_end = self.line_end();
            if line_end == self.text.len() {
                return;
            }
            let start = line_end + 1;
            let end = self.text[start..]
                .find('\n')
                .map_or(self.text.len(), |i| start + i);
            (start, end)
        };
        let mut used = 0;
        let mut position = start;
        for (i, g) in self.text[start..end].grapheme_indices(true) {
            let w = grapheme_width(g);
            if used + w > column {
                break;
            }
            used += w;
            position = start + i + g.len();
        }
        self.cursor = position;
    }

    fn layout(&self, width: u16) -> (Vec<Line<'static>>, Option<usize>) {
        let width = (width as usize).max(GUTTER_WIDTH + 1);
        let editing = self.phase == DecisionEditorPhase::Editing;
        let dim = Style::default().add_modifier(Modifier::DIM);
        let red = Style::default().fg(Color::Red);
        let mut lines: Vec<Line<'static>> = Vec::new();

        let prompt_style = Style::default().add_modifier(Modifier::BOLD);
        for row in wrap_plain(&self.prompt, width) {
            lines.push(Line::from(Span::styled(row, prompt_style)));
        }
        if !editing {
            lines.push(Line::from(Span::styled("Review your reply:", dim)));
        }

        let (rows, cursor_row) = self.body_rows(width - GUTTER_WIDTH, editing);
        let cursor_line = cursor_row.map(|row| lines.len() + row);
        for mut spans in rows {
            spans.insert(0, Span::styled(GUTTER, dim));
            lines.push(Line::from(spans));
        }

        let len = self.utf16_len();
        let in_bounds = len >= self.min_length && len <= self.max_length;
        lines.push(Line::from(Span::styled(
            format!("{len}/{}", self.max_length),
            if in_bounds { dim } else { red },
        )));
        if let Some(error) = &self.error {
            for row in wrap_plain(error, width) {
                lines.push(Line::from(Span::styled(row, red)));
            }
        }
        let hint = if editing {
            "Enter review · Ctrl+J newline · Esc cancel"
        } else {
            "Enter send · Esc edit · Ctrl+C cancel"
        };
        for row in wrap_plain(hint, width) {
            lines.push(Line::from(Span::styled(row, dim)));
        }
        (lines, cursor_line)
    }

    /// The text wrapped to `avail` columns, with the cursor reversed, and the row the cursor is on.
    fn body_rows(
        &self,
        avail: usize,
        show_cursor: bool,
    ) -> (Vec<Vec<Span<'static>>>, Option<usize>) {
        let cursor_style = Style::default().add_modifier(Modifier::REVERSED);
        let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
        let mut cursor_row = None;
        let mut offset = 0;
        for line in self.text.split('\n') {
            let mut spans: Vec<Span<'static>> = Vec::new();
            let mut plain = String::new();
            let mut used = 0;
            for (i, g) in line.grapheme_indices(true) {
                let shown = if g == "\t" { TAB_DISPLAY } else { g };
                let w = grapheme_width(g);
                if used > 0 && used + w > avail {
                    flush_plain(&mut plain, &mut spans);
                    rows.push(std::mem::take(&mut spans));
                    used = 0;
                }
                let start = offset + i;
                if show_cursor && start <= self.cursor && self.cursor < start + g.len() {
                    flush_plain(&mut plain, &mut spans);
                    spans.push(Span::styled(shown.to_string(), cursor_style));
                    cursor_row = Some(rows.len());
                } else {
                    plain.push_str(shown);
                }
                used += w;
            }
            if show_cursor && self.cursor == offset + line.len() {
                flush_plain(&mut plain, &mut spans);
                if used > 0 && used + 1 > avail {
                    rows.push(std::mem::take(&mut spans));
                }
                spans.push(Span::styled(" ", cursor_style));
                cursor_row = Some(rows.len());
            }
            flush_plain(&mut plain, &mut spans);
            rows.push(spans);
            offset += line.len() + 1;
        }
        (rows, cursor_row)
    }
}

fn flush_plain(plain: &mut String, spans: &mut Vec<Span<'static>>) {
    if !plain.is_empty() {
        spans.push(Span::raw(std::mem::take(plain)));
    }
}

fn grapheme_width(g: &str) -> usize {
    if g == "\t" {
        TAB_DISPLAY.len()
    } else {
        g.width()
    }
}

fn text_width(s: &str) -> usize {
    s.graphemes(true).map(grapheme_width).sum()
}

/// Hard-wrap at grapheme boundaries to `width` columns, keeping explicit newlines.
fn wrap_plain(s: &str, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for line in s.split('\n') {
        let mut row = String::new();
        let mut used = 0;
        for g in line.graphemes(true) {
            let w = grapheme_width(g);
            if used > 0 && used + w > width {
                rows.push(std::mem::take(&mut row));
                used = 0;
            }
            row.push_str(if g == "\t" { TAB_DISPLAY } else { g });
            used += w;
        }
        rows.push(row);
    }
    rows
}
