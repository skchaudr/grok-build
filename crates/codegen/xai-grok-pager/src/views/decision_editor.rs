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
/// Stands in for a grapheme that has no width of its own, so it stays visible and the cursor can rest on it.
const ZERO_WIDTH_DISPLAY: &str = "\u{fffd}";
/// Stands in for a grapheme wider than the whole row.
const TOO_WIDE_DISPLAY: &str = "…";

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
        match key.code {
            KeyCode::Esc => return self.cancel(),
            KeyCode::Enter if alt || key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.insert_str("\n");
            }
            KeyCode::Enter => return self.review(),
            KeyCode::Char(c) => return self.handle_char(c, key.modifiers),
            KeyCode::Backspace if ctrl || alt => self.delete(self.prev_word(), self.cursor),
            KeyCode::Backspace => self.delete(self.prev_grapheme(), self.cursor),
            KeyCode::Delete if ctrl || alt => self.delete(self.cursor, self.next_word()),
            KeyCode::Delete => self.delete(self.cursor, self.next_grapheme()),
            KeyCode::Left if ctrl || alt => self.cursor = self.prev_word(),
            KeyCode::Left => self.cursor = self.prev_grapheme(),
            KeyCode::Right if ctrl || alt => self.cursor = self.next_word(),
            KeyCode::Right => self.cursor = self.next_grapheme(),
            KeyCode::Up => self.move_up(),
            KeyCode::Down => self.move_down(),
            KeyCode::Home if ctrl => self.cursor = 0,
            KeyCode::Home => self.cursor = self.line_start(self.cursor),
            KeyCode::End if ctrl => self.cursor = self.text.len(),
            KeyCode::End => self.cursor = self.line_end(self.cursor),
            _ => return DecisionEditorOutcome::Ignored,
        }
        DecisionEditorOutcome::Changed
    }

    fn handle_char(&mut self, c: char, modifiers: KeyModifiers) -> DecisionEditorOutcome {
        if modifiers.intersects(KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META) {
            return DecisionEditorOutcome::Ignored;
        }
        let ctrl = modifiers.contains(KeyModifiers::CONTROL);
        let alt = modifiers.contains(KeyModifiers::ALT);
        match (ctrl, alt) {
            (true, false) => match c.to_ascii_lowercase() {
                'c' => return self.cancel(),
                'a' => self.cursor = self.line_start(self.cursor),
                'e' => self.cursor = self.line_end(self.cursor),
                // Many terminals send Ctrl+H for Backspace and Ctrl+J for a modified Enter.
                'h' => self.delete(self.prev_grapheme(), self.cursor),
                'j' => self.insert_str("\n"),
                'k' => self.delete(self.cursor, self.line_end(self.cursor)),
                'u' => self.delete(self.line_start(self.cursor), self.cursor),
                'w' => self.delete(self.prev_word(), self.cursor),
                _ => return DecisionEditorOutcome::Ignored,
            },
            (false, true) => match c.to_ascii_lowercase() {
                'b' => self.cursor = self.prev_word(),
                'f' => self.cursor = self.next_word(),
                _ => return DecisionEditorOutcome::Ignored,
            },
            // Ctrl+Alt together is how AltGr characters such as `@` arrive on some layouts.
            _ => match c {
                '\n' | '\r' => self.insert_str("\n"),
                '\t' => self.insert_str("\t"),
                c if c.is_control() => return DecisionEditorOutcome::Ignored,
                c => self.insert_str(c.encode_utf8(&mut [0; 4])),
            },
        }
        DecisionEditorOutcome::Changed
    }

    fn handle_review_key(&mut self, key: KeyEvent) -> DecisionEditorOutcome {
        let plain = (key.modifiers - KeyModifiers::SHIFT).is_empty();
        match key.code {
            KeyCode::Char('c') if key.modifiers == KeyModifiers::CONTROL => self.cancel(),
            // Esc keeps the typed text: it returns to editing, where a second Esc cancels.
            KeyCode::Esc => self.edit(),
            // A held Enter that opened the review must not also confirm it.
            KeyCode::Enter if key.modifiers.is_empty() && key.kind == KeyEventKind::Press => {
                self.confirm()
            }
            KeyCode::Char('e' | 'E') if plain => self.edit(),
            _ => DecisionEditorOutcome::Ignored,
        }
    }

    fn insert_str(&mut self, s: &str) {
        self.text.insert_str(self.cursor, s);
        self.cursor += s.len();
        self.error = None;
    }

    /// Remove the bytes from `start` to `end` and leave the cursor at `start`.
    fn delete(&mut self, start: usize, end: usize) {
        if start < end {
            self.text.replace_range(start..end, "");
            self.cursor = start;
            self.error = None;
        }
    }

    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |i| i + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.text[at..].find('\n').map_or(self.text.len(), |i| at + i)
    }

    fn prev_grapheme(&self) -> usize {
        let start = self.line_start(self.cursor);
        if self.cursor == start {
            // Step over the newline before this line, if there is one.
            return start.saturating_sub(1);
        }
        self.text[start..self.line_end(self.cursor)]
            .grapheme_indices(true)
            .map(|(i, _)| start + i)
            .take_while(|at| *at < self.cursor)
            .last()
            .unwrap_or(start)
    }

    fn next_grapheme(&self) -> usize {
        let end = self.line_end(self.cursor);
        if self.cursor == end {
            return (end + 1).min(self.text.len());
        }
        let start = self.line_start(self.cursor);
        self.text[start..end]
            .grapheme_indices(true)
            .map(|(i, g)| start + i + g.len())
            .find(|at| *at > self.cursor)
            .unwrap_or(end)
    }

    fn prev_word(&self) -> usize {
        self.text[..self.cursor]
            .trim_end()
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(i, c)| i + c.len_utf8())
    }

    fn next_word(&self) -> usize {
        let tail = &self.text[self.cursor..];
        let word = tail.len() - tail.trim_start().len();
        let end = tail[word..]
            .find(char::is_whitespace)
            .map_or(tail.len(), |i| word + i);
        self.cursor + end
    }

    /// To the same column of the line above, or to the start of the text from the first line.
    fn move_up(&mut self) {
        let start = self.line_start(self.cursor);
        self.cursor = if start == 0 {
            0
        } else {
            self.at_column(self.line_start(start - 1), self.cursor_column())
        };
    }

    /// To the same column of the line below, or to the end of the text from the last line.
    fn move_down(&mut self) {
        let end = self.line_end(self.cursor);
        self.cursor = if end == self.text.len() {
            end
        } else {
            self.at_column(end + 1, self.cursor_column())
        };
    }

    fn cursor_column(&self) -> usize {
        self.text[self.line_start(self.cursor)..self.cursor]
            .graphemes(true)
            .map(|g| display_grapheme(g, usize::MAX).1)
            .sum()
    }

    /// The byte offset at display column `column`, or the end, of the line starting at `start`.
    fn at_column(&self, start: usize, column: usize) -> usize {
        let mut at = start;
        let mut used = 0;
        for g in self.text[start..self.line_end(start)].graphemes(true) {
            used += display_grapheme(g, usize::MAX).1;
            if used > column {
                break;
            }
            at += g.len();
        }
        at
    }

    fn layout(&self, width: u16) -> (Vec<Line<'static>>, Option<usize>) {
        let width = usize::from(width);
        if width == 0 {
            return (Vec::new(), None);
        }
        let editing = self.phase == DecisionEditorPhase::Editing;
        let dim = Style::default().add_modifier(Modifier::DIM);
        let red = Style::default().fg(Color::Red);

        let mut lines = Vec::new();
        push_wrapped(
            &mut lines,
            &self.prompt,
            width,
            Style::default().add_modifier(Modifier::BOLD),
        );

        // Drop the gutter when it would not leave room for a double-width character.
        let gutter = width >= GUTTER_WIDTH + 2;
        let text_width = if gutter { width - GUTTER_WIDTH } else { width };
        let (rows, cursor_row) = self.text_rows(text_width, editing);
        let cursor_line = cursor_row.map(|row| lines.len() + row);
        lines.extend(rows.into_iter().map(|row| row.into_line(gutter)));

        if let Some(error) = &self.error {
            push_wrapped(&mut lines, error, width, red);
        }
        let len = self.utf16_len();
        let mut status = format!("{len}/{} characters", self.max_length);
        if len < self.min_length && self.min_length > 1 {
            status.push_str(&format!(" (at least {})", self.min_length));
        }
        let status_style = if len > self.max_length { red } else { dim };
        push_wrapped(&mut lines, &status, width, status_style);
        let hints = if editing {
            "Enter review · Shift+Enter or Ctrl+J new line · Esc cancel"
        } else {
            "Enter send · Esc edit · Ctrl+C cancel"
        };
        push_wrapped(&mut lines, hints, width, dim);
        (lines, cursor_line)
    }

    /// The text wrapped to `width` columns, and the row holding the cursor when it is shown.
    fn text_rows(&self, width: usize, show_cursor: bool) -> (Vec<TextRow>, Option<usize>) {
        let mut rows = Vec::new();
        let mut cursor_row = None;
        let mut offset = 0;
        for line in self.text.split('\n') {
            let mut row = TextRow::default();
            for g in line.graphemes(true) {
                let (shown, shown_width) = display_grapheme(g, width);
                if row.width + shown_width > width {
                    rows.push(std::mem::take(&mut row));
                }
                let end = offset + g.len();
                let under_cursor = show_cursor && (offset..end).contains(&self.cursor);
                if under_cursor {
                    cursor_row = Some(rows.len());
                }
                row.push(shown, shown_width, under_cursor);
                offset = end;
            }
            if show_cursor && self.cursor == offset {
                // The cursor sits after the last character and needs a cell of its own.
                if row.width + 1 > width {
                    rows.push(std::mem::take(&mut row));
                }
                cursor_row = Some(rows.len());
                row.push(" ", 1, true);
            }
            rows.push(row);
            // Step over the newline.
            offset += 1;
        }
        (rows, cursor_row)
    }
}

/// One display row of the text, split around the cursor cell.
#[derive(Default)]
struct TextRow {
    before: String,
    cursor: Option<String>,
    after: String,
    width: usize,
}

impl TextRow {
    fn push(&mut self, shown: &str, width: usize, under_cursor: bool) {
        if under_cursor {
            self.cursor = Some(shown.to_string());
        } else if self.cursor.is_some() {
            self.after.push_str(shown);
        } else {
            self.before.push_str(shown);
        }
        self.width += width;
    }

    fn into_line(self, gutter: bool) -> Line<'static> {
        let mut spans = Vec::new();
        if gutter {
            spans.push(Span::styled(GUTTER, Style::default().add_modifier(Modifier::DIM)));
        }
        if !self.before.is_empty() {
            spans.push(Span::raw(self.before));
        }
        if let Some(cursor) = self.cursor {
            spans.push(Span::styled(
                cursor,
                Style::default().add_modifier(Modifier::REVERSED),
            ));
        }
        if !self.after.is_empty() {
            spans.push(Span::raw(self.after));
        }
        Line::from(spans)
    }
}

/// What to draw for one grapheme in a row of `max_width` (at least 1) columns, and its width in columns.
fn display_grapheme(g: &str, max_width: usize) -> (&str, usize) {
    if g == "\t" {
        let width = TAB_DISPLAY.len().min(max_width);
        return (&TAB_DISPLAY[..width], width);
    }
    match g.width() {
        0 => (ZERO_WIDTH_DISPLAY, 1),
        width if width > max_width => (TOO_WIDE_DISPLAY, 1),
        width => (g, width),
    }
}

fn push_wrapped(lines: &mut Vec<Line<'static>>, text: &str, width: usize, style: Style) {
    lines.extend(
        wrap_words(text, width)
            .into_iter()
            .map(|row| Line::from(Span::styled(row, style))),
    );
}

/// Wrap at whitespace, keeping line breaks; a word longer than a row is split between graphemes.
fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    for paragraph in text.trim().lines() {
        let mut row = String::new();
        let mut used = 0;
        for word in paragraph.split_whitespace() {
            let word: String = word.chars().filter(|c| !c.is_control()).collect();
            if word.is_empty() {
                continue;
            }
            if used > 0 {
                if used + 1 + word.width() <= width {
                    row.push(' ');
                    used += 1;
                } else {
                    rows.push(std::mem::take(&mut row));
                    used = 0;
                }
            }
            for g in word.graphemes(true) {
                let (shown, shown_width) = display_grapheme(g, width);
                if used + shown_width > width {
                    rows.push(std::mem::take(&mut row));
                    used = 0;
                }
                row.push_str(shown);
                used += shown_width;
            }
        }
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(editor: &mut DecisionEditor, code: KeyCode, modifiers: KeyModifiers) -> DecisionEditorOutcome {
        editor.handle_key(KeyEvent::new(code, modifiers))
    }

    fn reviewing(text: &str) -> DecisionEditor {
        let mut editor = DecisionEditor::new("Why?", 1, 20).unwrap();
        editor.handle_paste(text);
        press(&mut editor, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(editor.phase(), DecisionEditorPhase::Review);
        editor
    }

    #[test]
    fn escape_in_review_keeps_the_text_and_ctrl_c_cancels() {
        let mut editor = reviewing("keep me");
        assert_eq!(press(&mut editor, KeyCode::Esc, KeyModifiers::NONE), DecisionEditorOutcome::Changed);
        assert_eq!((editor.phase(), editor.text()), (DecisionEditorPhase::Editing, "keep me"));
        assert_eq!(press(&mut editor, KeyCode::Char('c'), KeyModifiers::CONTROL), DecisionEditorOutcome::Cancelled);
        let mut editor = reviewing("x");
        assert_eq!(press(&mut editor, KeyCode::Char('c'), KeyModifiers::CONTROL), DecisionEditorOutcome::Cancelled);
    }

    #[test]
    fn a_held_enter_does_not_confirm_the_review() {
        let mut editor = reviewing("ship");
        let repeat = KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, KeyEventKind::Repeat);
        assert_eq!(editor.handle_key(repeat), DecisionEditorOutcome::Ignored);
        assert_eq!(
            press(&mut editor, KeyCode::Enter, KeyModifiers::NONE),
            DecisionEditorOutcome::Confirmed("ship".to_string())
        );
    }

    #[test]
    fn bounds_count_utf16_units_and_whitespace_is_preserved() {
        let mut editor = DecisionEditor::new("Why?", 1, 3).unwrap();
        editor.handle_paste("\u{1f600}\u{1f600}");
        press(&mut editor, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(editor.phase(), DecisionEditorPhase::Editing);
        assert!(editor.error().is_some());
        let mut editor = reviewing("  a\n b ");
        assert_eq!(
            press(&mut editor, KeyCode::Enter, KeyModifiers::NONE),
            DecisionEditorOutcome::Confirmed("  a\n b ".to_string())
        );
    }
}
