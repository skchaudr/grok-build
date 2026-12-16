//! Renders a resolved PI Workflows decision (`pi-workflows.decision-presentation.v1`
//! plus its keyed choice map) into styled lines.
//!
//! The renderer is a pure function of its inputs: it knows nothing about modal state,
//! transport or the piw viewer, so the ACPX gate detail and a Live Run view can both
//! call it. Every returned line fits within `width`. Malformed content degrades to a
//! short dim note; raw JSON is never dumped.

use std::borrow::Cow;

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use serde_json::Value;
use unicode_width::UnicodeWidthChar;

use crate::render::line_utils::is_unsafe_display_char;
use crate::theme::Theme;

const PRESENTATION_SCHEMA: &str = "pi-workflows.decision-presentation.v1";

// Mirror the server limits in `decision-presentation.ts` so a hostile or broken
// payload cannot make a frame unbounded.
const MAX_BLOCKS: usize = 256;
const MAX_ITEMS: usize = 256;
/// Per-string cap. Above the server's 16k limit because the integrator may inline
/// resolved artifacts.
const MAX_TEXT_CHARS: usize = 64_000;

/// Render a resolved decision: summary, ordered presentation blocks, then the keyed
/// choices with any text requirement.
pub fn decision_lines(
    presentation: &Value,
    choices: &Value,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    if width == 0 {
        return Vec::new();
    }
    let mut out = Out {
        lines: Vec::new(),
        width,
        theme,
        tight: false,
    };
    render_presentation(&mut out, &unwrap_escaped(presentation));
    render_choices(&mut out, &unwrap_escaped(choices));
    out.lines
}

/// Contracts sometimes carry the object as a JSON-encoded string.
fn unwrap_escaped(value: &Value) -> Cow<'_, Value> {
    if let Value::String(raw) = value {
        if let Ok(parsed) = serde_json::from_str::<Value>(raw) {
            if parsed.is_object() {
                return Cow::Owned(parsed);
            }
        }
    }
    Cow::Borrowed(value)
}

struct Out<'a> {
    lines: Vec<Line<'static>>,
    width: usize,
    theme: &'a Theme,
    /// Set after a section rule so the next block sits directly under it.
    tight: bool,
}

impl Out<'_> {
    /// Separator between blocks: never leading, never doubled.
    fn blank(&mut self) {
        if self.tight {
            self.tight = false;
            return;
        }
        let last_is_blank = self.lines.last().is_none_or(|l| l.spans.is_empty());
        if !last_is_blank {
            self.lines.push(Line::default());
        }
    }

    fn nest(&self) -> usize {
        if self.width >= 8 { 2 } else { 0 }
    }

    fn text(&mut self, text: &str, style: Style) {
        self.indented(0, text, style);
    }

    fn note(&mut self, text: &str) {
        let style = Style::default().fg(self.theme.gray_dim);
        self.text(text, style);
    }

    fn indented(&mut self, indent: usize, text: &str, style: Style) {
        let indent = if indent * 2 > self.width { 0 } else { indent };
        let body_w = self.width - indent;
        for src_line in text.split('\n') {
            for row in wrap_words(src_line, body_w) {
                let mut spans = Vec::with_capacity(2);
                if indent > 0 {
                    spans.push(Span::raw(" ".repeat(indent)));
                }
                spans.push(Span::styled(row, style));
                self.lines.push(Line::from(spans));
            }
        }
    }

    /// `prefix` on the first row, body wrapped with a hanging indent beneath it.
    /// When the prefix would eat more than half the width it gets its own row instead.
    fn hanging(&mut self, prefix: &str, prefix_style: Style, text: &str, style: Style) {
        let indent = display_width(prefix);
        if indent == 0 || indent * 2 > self.width {
            for row in hard_wrap(prefix.trim_end(), self.width) {
                self.lines.push(Line::from(Span::styled(row, prefix_style)));
            }
            self.indented(self.nest(), text, style);
            return;
        }
        let body_w = self.width - indent;
        let rows = text
            .split('\n')
            .flat_map(|src_line| wrap_words(src_line, body_w));
        for (idx, row) in rows.enumerate() {
            let lead = if idx == 0 {
                Span::styled(prefix.to_string(), prefix_style)
            } else {
                Span::raw(" ".repeat(indent))
            };
            self.lines
                .push(Line::from(vec![lead, Span::styled(row, style)]));
        }
    }

    fn section(&mut self, title: &str) {
        self.tight = false;
        self.blank();
        let prefix = "── ";
        let used = display_width(prefix) + display_width(title) + 1;
        if used > self.width {
            let style = Style::default()
                .fg(self.theme.gray)
                .add_modifier(Modifier::BOLD);
            self.text(title, style);
        } else {
            let trail = "─".repeat(self.width - used);
            self.lines.push(Line::from(vec![
                Span::styled(prefix, Style::default().fg(self.theme.gray_dim)),
                Span::styled(
                    format!("{title} "),
                    Style::default()
                        .fg(self.theme.gray)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(trail, Style::default().fg(self.theme.gray_dim)),
            ]));
        }
        self.tight = true;
    }

    fn preformatted(&mut self, text: &str) {
        let gutter = if self.width >= 8 { "│ " } else { "" };
        let body_w = self.width - display_width(gutter);
        let style = Style::default().fg(self.theme.md_code);
        for src_line in text.split('\n') {
            for row in hard_wrap(src_line, body_w) {
                let mut spans = Vec::with_capacity(2);
                if !gutter.is_empty() {
                    spans.push(Span::styled(
                        gutter,
                        Style::default().fg(self.theme.gray_dim),
                    ));
                }
                spans.push(Span::styled(row, style));
                self.lines.push(Line::from(spans));
            }
        }
    }
}

fn render_presentation(out: &mut Out<'_>, presentation: &Value) {
    let Some(obj) = presentation.as_object() else {
        out.note("decision presentation unavailable");
        return;
    };
    if obj
        .get("schema")
        .is_some_and(|s| s.as_str() != Some(PRESENTATION_SCHEMA))
    {
        out.note("unrecognized presentation schema; showing what can be read");
    }

    let summary = display_text(obj.get("summary"), true);
    if let Some(summary) = &summary {
        let style = Style::default()
            .fg(out.theme.text_primary)
            .add_modifier(Modifier::BOLD);
        out.text(summary, style);
    }

    let blocks = match obj.get("blocks") {
        Some(Value::Array(blocks)) => blocks.as_slice(),
        Some(Value::Null) | None => &[],
        Some(_) => {
            out.blank();
            out.note("[malformed blocks]");
            return;
        }
    };
    if summary.is_none() && blocks.is_empty() {
        out.note("no presentation content");
        return;
    }
    for block in blocks.iter().take(MAX_BLOCKS) {
        render_block(out, block);
    }
    if blocks.len() > MAX_BLOCKS {
        out.blank();
        out.note(&format!("… +{} more blocks", blocks.len() - MAX_BLOCKS));
    }
}

fn render_block(out: &mut Out<'_>, block: &Value) {
    let kind = block.get("kind").and_then(Value::as_str).unwrap_or("");
    match kind {
        "section" => match display_text(block.get("title"), false) {
            Some(title) => out.section(&title),
            None => malformed(out, kind),
        },
        "paragraph" => match display_text(block.get("text"), true) {
            Some(text) => {
                out.blank();
                let style = Style::default().fg(out.theme.md_text);
                out.text(&text, style);
            }
            None => malformed(out, kind),
        },
        "preformatted" => match display_text(block.get("text"), true) {
            Some(text) => {
                out.blank();
                out.preformatted(&text);
            }
            None => malformed(out, kind),
        },
        "bullets" => match non_empty_items(block) {
            Some(items) => {
                out.blank();
                let marker = Style::default().fg(out.theme.md_muted);
                let body = Style::default().fg(out.theme.md_text);
                for item in items.iter().take(MAX_ITEMS) {
                    match display_text(Some(item), false) {
                        Some(text) => out.hanging("• ", marker, &text, body),
                        None => out.hanging("• ", marker, "[malformed item]", dim(out)),
                    }
                }
                note_more_items(out, items.len());
            }
            None => malformed(out, kind),
        },
        "fields" => match non_empty_items(block) {
            Some(items) => {
                out.blank();
                render_fields(out, items);
                note_more_items(out, items.len());
            }
            None => malformed(out, kind),
        },
        "" => malformed(out, ""),
        _ => {
            out.blank();
            out.note("[unsupported block]");
        }
    }
}

fn render_fields(out: &mut Out<'_>, items: &[Value]) {
    let fields: Vec<Option<(String, String)>> = items
        .iter()
        .take(MAX_ITEMS)
        .map(|item| {
            let label = display_text(item.get("label"), false)?;
            let value = display_text(item.get("value"), false)?;
            Some((label, value))
        })
        .collect();

    // Align values in one column when labels are short enough to share it.
    let cap = out.width / 3;
    let column = fields
        .iter()
        .flatten()
        .map(|(label, _)| display_width(label))
        .filter(|w| *w <= cap)
        .max()
        .unwrap_or(0);

    let label_style = Style::default().fg(out.theme.gray);
    let value_style = Style::default().fg(out.theme.text_primary);
    for field in fields {
        let Some((label, value)) = field else {
            out.note("[malformed field]");
            continue;
        };
        let label_w = display_width(&label);
        let pad = column.saturating_sub(label_w);
        let prefix = format!("{label}: {}", " ".repeat(pad));
        out.hanging(&prefix, label_style, &value, value_style);
    }
}

fn render_choices(out: &mut Out<'_>, choices: &Value) {
    out.section("Choices");
    let Some(map) = choices.as_object().filter(|m| !m.is_empty()) else {
        out.note("no choices declared");
        return;
    };
    let key_style = Style::default()
        .fg(out.theme.warning)
        .add_modifier(Modifier::BOLD);
    let label_style = Style::default()
        .fg(out.theme.text_primary)
        .add_modifier(Modifier::BOLD);
    let input_style = Style::default().fg(out.theme.gray);

    for (key, choice) in map.iter().take(MAX_ITEMS) {
        let key = display_text_str(key, false).unwrap_or_else(|| "?".to_string());
        let prefix = format!("[{key}] ");
        let label = match choice {
            Value::String(_) => display_text(Some(choice), false),
            _ => display_text(choice.get("label"), false),
        };
        match label {
            Some(label) => out.hanging(&prefix, key_style, &label, label_style),
            None => out.hanging(&prefix, key_style, "(no label)", dim(out)),
        }
        if let Some(input) = choice.get("input").filter(|v| !v.is_null()) {
            out.indented(out.nest(), &input_requirement(input), input_style);
        }
    }
    note_more_items(out, map.len());
}

fn input_requirement(input: &Value) -> String {
    if input.get("kind").and_then(Value::as_str) != Some("text") {
        return "↳ requires input in an unsupported format".to_string();
    }
    let mut text = String::from("↳ requires text");
    if let Some(name) = display_text(input.get("name"), false) {
        text.push_str(&format!(" \"{name}\""));
    }
    let min = input.get("minLength").and_then(Value::as_u64);
    let max = input.get("maxLength").and_then(Value::as_u64);
    match (min, max) {
        (Some(min), Some(max)) => text.push_str(&format!(" ({min}–{max} chars)")),
        (Some(min), None) => text.push_str(&format!(" (at least {min} chars)")),
        (None, Some(max)) => text.push_str(&format!(" (up to {max} chars)")),
        (None, None) => {}
    }
    if let Some(prompt) = display_text(input.get("prompt"), false) {
        text.push_str(": ");
        text.push_str(&prompt);
    }
    text
}

fn dim(out: &Out<'_>) -> Style {
    Style::default().fg(out.theme.gray_dim)
}

fn malformed(out: &mut Out<'_>, kind: &str) {
    out.blank();
    if kind.is_empty() {
        out.note("[malformed block]");
    } else {
        out.note(&format!("[malformed {kind} block]"));
    }
}

fn note_more_items(out: &mut Out<'_>, total: usize) {
    if total > MAX_ITEMS {
        out.note(&format!("… +{} more items", total - MAX_ITEMS));
    }
}

fn non_empty_items(block: &Value) -> Option<&[Value]> {
    block
        .get("items")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
        .map(Vec::as_slice)
}

/// A sanitized, non-blank string field; `None` for anything else.
fn display_text(value: Option<&Value>, multiline: bool) -> Option<String> {
    display_text_str(value?.as_str()?, multiline)
}

fn display_text_str(raw: &str, multiline: bool) -> Option<String> {
    let cleaned = clean(raw, multiline);
    let trimmed = cleaned.trim_end().trim_start_matches('\n');
    if trimmed.trim().is_empty() {
        return None;
    }
    Some(if multiline {
        trimmed.to_string()
    } else {
        trimmed.trim_start().to_string()
    })
}

/// Server-controlled text is painted straight into the terminal buffer: strip the
/// shared unsafe set (escape/control injection, bidi spoofing), normalize line breaks
/// and tabs, and cap the length.
fn clean(raw: &str, multiline: bool) -> String {
    let line_break = if multiline { '\n' } else { ' ' };
    let mut out = String::with_capacity(raw.len().min(MAX_TEXT_CHARS));
    let mut count = 0usize;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if count >= MAX_TEXT_CHARS {
            out.push(line_break);
            out.push_str("… [truncated]");
            break;
        }
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    continue;
                }
                out.push(line_break);
            }
            '\n' | '\u{0085}' | '\u{2028}' | '\u{2029}' => out.push(line_break),
            '\t' => out.push_str("    "),
            c if c.is_control() || is_unsafe_display_char(c) => continue,
            c => out.push(c),
        }
        count += 1;
    }
    out
}

fn display_width(text: &str) -> usize {
    text.chars()
        .map(|c| UnicodeWidthChar::width(c).unwrap_or(0))
        .sum()
}

/// Word-wrap one source line to `width` (>= 1) columns. Always returns at least one
/// row so blank source lines survive.
fn wrap_words(line: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;
    for word in line.split_whitespace() {
        let word_w = display_width(word);
        if !cur.is_empty() && cur_w + 1 + word_w <= width {
            cur.push(' ');
            cur.push_str(word);
            cur_w += 1 + word_w;
            continue;
        }
        if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        if word_w <= width {
            cur.push_str(word);
            cur_w = word_w;
        } else {
            let mut pieces = hard_wrap(word, width);
            cur = pieces.pop().unwrap_or_default();
            cur_w = display_width(&cur);
            out.extend(pieces);
        }
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

/// Break at column boundaries, preserving spacing. A glyph wider than the whole
/// width is replaced with `…` so no row can overflow.
fn hard_wrap(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;
    for mut ch in text.chars() {
        let mut ch_w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if ch_w > width {
            ch = '…';
            ch_w = 1;
        }
        if cur_w + ch_w > width && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
        cur.push(ch);
        cur_w += ch_w;
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}
