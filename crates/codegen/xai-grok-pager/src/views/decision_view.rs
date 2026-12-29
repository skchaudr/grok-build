//! Renders a resolved PI Workflows decision (`pi-workflows.decision-presentation.v1`
//! plus its keyed choice map) into styled lines.
//!
//! The renderer is a pure function of its inputs: it knows nothing about modal state,
//! transport or the piw viewer, so the ACPX gate detail and a Live Run view can both
//! call it. Every returned line fits within `width`. Malformed content degrades to a
//! short dim note; raw JSON is never dumped.

use std::borrow::Cow;
use std::iter::Peekable;
use std::str::Chars;

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use serde_json::Value;
use unicode_width::UnicodeWidthStr;

use crate::render::line_utils::is_unsafe_display_char;
use crate::theme::Theme;

const PRESENTATION_SCHEMA: &str = "pi-workflows.decision-presentation.v1";

// Mirror the server limits in `decision-presentation.ts` so a hostile or broken
// payload cannot make a frame unbounded.
const MAX_BLOCKS: usize = 256;
const MAX_ITEMS: usize = 256;
/// Per-string cap. Above the server's 16k limit because the integrator may inline
/// resolved artifacts.
const MAX_TEXT_CHARS: usize = 256_000;
/// Line budget, applied to the presentation and to the choices separately so a huge
/// artifact can never push the choices out.
const MAX_LINES: usize = 20_000;
/// Bound on nested `{"$escaped": ...}` sentinels.
const MAX_ESCAPE_DEPTH: usize = 8;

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
        limit: MAX_LINES,
        clipped: false,
    };
    render_presentation(&mut out, &resolve(presentation));
    out.next_budget();
    render_choices(&mut out, &resolve(choices));
    out.next_budget();
    out.lines
}

/// Render only the decision presentation (summary + blocks), for views that render interactive choices separately.
pub fn decision_presentation_lines(
    presentation: &Value,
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
        limit: MAX_LINES,
        clipped: false,
    };
    render_presentation(&mut out, &resolve(presentation));
    out.next_budget();
    out.lines
}

/// Contracts sometimes wrap a value in `{"$escaped": ...}` sentinels.
fn unwrap_escaped(mut value: &Value) -> &Value {
    for _ in 0..MAX_ESCAPE_DEPTH {
        let Some(inner) = value
            .as_object()
            .filter(|obj| obj.len() == 1)
            .and_then(|obj| obj.get("$escaped"))
        else {
            break;
        };
        value = inner;
    }
    value
}

/// Unwrap sentinels, and parse the object when it arrives as a JSON-encoded string.
fn resolve(value: &Value) -> Cow<'_, Value> {
    let value = unwrap_escaped(value);
    let parsed = value
        .as_str()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
    match parsed.as_ref().map(unwrap_escaped) {
        Some(inner) if inner.is_object() => Cow::Owned(inner.clone()),
        _ => Cow::Borrowed(value),
    }
}

fn field<'v>(value: &'v Value, key: &str) -> Option<&'v Value> {
    value.get(key).map(unwrap_escaped)
}

struct Out<'a> {
    lines: Vec<Line<'static>>,
    width: usize,
    theme: &'a Theme,
    /// Set after a section rule so the next block sits directly under it.
    tight: bool,
    /// `lines` never grows past this; see `next_budget`.
    limit: usize,
    /// Set once a line was dropped because of `limit`.
    clipped: bool,
}

impl Out<'_> {
    fn push(&mut self, line: Line<'static>) {
        if self.lines.len() >= self.limit {
            self.clipped = true;
        } else {
            self.lines.push(line);
        }
    }

    /// Say so if the part just rendered was cut, then open a fresh line budget.
    fn next_budget(&mut self) {
        self.limit = self.lines.len() + MAX_LINES;
        if self.clipped {
            self.clipped = false;
            self.tight = false;
            self.blank();
            self.note("… content truncated");
        }
    }

    /// Separator between blocks: never leading, never doubled.
    fn blank(&mut self) {
        if self.tight {
            self.tight = false;
            return;
        }
        let last_is_blank = self.lines.last().is_none_or(|l| l.spans.is_empty());
        if !last_is_blank {
            self.push(Line::default());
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
            if self.clipped {
                return;
            }
            for row in wrap_words(src_line, body_w) {
                let mut spans = Vec::with_capacity(2);
                if indent > 0 {
                    spans.push(Span::raw(" ".repeat(indent)));
                }
                spans.push(Span::styled(row, style));
                self.push(Line::from(spans));
            }
        }
    }

    /// `prefix` on the first row, body wrapped with a hanging indent beneath it.
    /// When the prefix would eat more than half the width it gets its own row instead.
    fn hanging(&mut self, prefix: &str, prefix_style: Style, text: &str, style: Style) {
        let indent = display_width(prefix);
        if indent == 0 || indent * 2 > self.width {
            self.text(prefix.trim_end(), prefix_style);
            self.indented(self.nest(), text, style);
            return;
        }
        let body_w = self.width - indent;
        let mut first = true;
        for src_line in text.split('\n') {
            if self.clipped {
                return;
            }
            for row in wrap_words(src_line, body_w) {
                let lead = if first {
                    Span::styled(prefix.to_string(), prefix_style)
                } else {
                    Span::raw(" ".repeat(indent))
                };
                first = false;
                self.push(Line::from(vec![lead, Span::styled(row, style)]));
            }
        }
    }

    fn section(&mut self, title: &str) {
        self.tight = false;
        self.blank();
        let prefix = "── ";
        let used = display_width(prefix) + display_width(title) + 1;
        let rule_style = Style::default().fg(self.theme.gray_dim);
        let title_style = Style::default()
            .fg(self.theme.gray)
            .add_modifier(Modifier::BOLD);
        if used > self.width {
            self.text(title, title_style);
        } else {
            let trail = "─".repeat(self.width - used);
            self.push(Line::from(vec![
                Span::styled(prefix, rule_style),
                Span::styled(format!("{title} "), title_style),
                Span::styled(trail, rule_style),
            ]));
        }
        self.tight = true;
    }

    fn preformatted(&mut self, text: &str) {
        let gutter = if self.width >= 8 { "│ " } else { "" };
        let body_w = self.width - display_width(gutter);
        let gutter_style = Style::default().fg(self.theme.gray_dim);
        let style = Style::default().fg(self.theme.md_code);
        for src_line in text.split('\n') {
            if self.clipped {
                return;
            }
            for row in hard_wrap(src_line, body_w) {
                let mut spans = Vec::with_capacity(2);
                if !gutter.is_empty() {
                    spans.push(Span::styled(gutter, gutter_style));
                }
                spans.push(Span::styled(row, style));
                self.push(Line::from(spans));
            }
        }
    }
}

fn render_presentation(out: &mut Out<'_>, presentation: &Value) {
    if !presentation.is_object() {
        out.note("decision presentation unavailable");
        return;
    }
    if field(presentation, "schema").is_some_and(|s| s.as_str() != Some(PRESENTATION_SCHEMA)) {
        out.note("unrecognized presentation schema; showing what can be read");
    }

    let summary = display_text(field(presentation, "summary"), true);
    let blocks = match field(presentation, "blocks") {
        Some(Value::Array(blocks)) => Some(blocks.as_slice()),
        Some(Value::Null) | None => Some(&[][..]),
        Some(_) => None,
    };

    match &summary {
        Some(summary) => {
            let style = Style::default()
                .fg(out.theme.text_primary)
                .add_modifier(Modifier::BOLD);
            out.text(summary, style);
        }
        None if blocks.is_some_and(|b| b.is_empty()) => {
            out.note("no presentation content");
            return;
        }
        None => out.note("[summary unavailable]"),
    }

    let Some(blocks) = blocks else {
        out.blank();
        out.note("[malformed blocks]");
        return;
    };
    for block in blocks.iter().take(MAX_BLOCKS) {
        if out.clipped {
            return;
        }
        render_block(out, unwrap_escaped(block));
    }
    if blocks.len() > MAX_BLOCKS {
        out.blank();
        out.note(&format!("… +{} more blocks", blocks.len() - MAX_BLOCKS));
    }
}

fn render_block(out: &mut Out<'_>, block: &Value) {
    let kind = field(block, "kind").and_then(Value::as_str).unwrap_or("");
    match kind {
        "section" => match display_text(field(block, "title"), false) {
            Some(title) => out.section(&title),
            None => malformed(out, kind),
        },
        "paragraph" => match display_text(field(block, "text"), true) {
            Some(text) => {
                out.blank();
                let style = Style::default().fg(out.theme.md_text);
                out.text(&text, style);
            }
            None => malformed(out, kind),
        },
        "preformatted" => match display_text(field(block, "text"), true) {
            Some(text) => {
                out.blank();
                out.preformatted(&text);
            }
            None => malformed(out, kind),
        },
        "bullets" => match non_empty_items(block) {
            Some(items) => {
                out.blank();
                render_bullets(out, items);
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

fn render_bullets(out: &mut Out<'_>, items: &[Value]) {
    let marker = Style::default().fg(out.theme.md_muted);
    let body = Style::default().fg(out.theme.md_text);
    for item in items.iter().take(MAX_ITEMS) {
        if out.clipped {
            return;
        }
        match display_text(Some(item), true) {
            Some(text) => out.hanging("• ", marker, &text, body),
            None => out.hanging("• ", marker, "[malformed item]", dim(out)),
        }
    }
}

fn render_fields(out: &mut Out<'_>, items: &[Value]) {
    // `None` is a malformed field; an inner `None` is a field whose value is blank.
    let fields: Vec<Option<(String, Option<String>)>> = items
        .iter()
        .take(MAX_ITEMS)
        .map(|item| {
            let item = unwrap_escaped(item);
            let label = display_text(field(item, "label"), false)?;
            let value = field(item, "value")?.as_str()?;
            Some((label, display_text_str(value, true)))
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
    for entry in fields {
        if out.clipped {
            return;
        }
        let Some((label, value)) = entry else {
            out.note("[malformed field]");
            continue;
        };
        let pad = column.saturating_sub(display_width(&label));
        let prefix = format!("{label}: {}", " ".repeat(pad));
        match value {
            Some(value) => out.hanging(&prefix, label_style, &value, value_style),
            None => out.hanging(&prefix, label_style, "(empty)", dim(out)),
        }
    }
}

fn render_choices(out: &mut Out<'_>, choices: &Value) {
    out.section("Choices");
    let map = match choices {
        Value::Object(map) if !map.is_empty() => map,
        Value::Object(_) | Value::Null => {
            out.note("no choices declared");
            return;
        }
        _ => {
            out.note("[malformed choices]");
            return;
        }
    };
    let key_style = Style::default()
        .fg(out.theme.warning)
        .add_modifier(Modifier::BOLD);
    let label_style = Style::default()
        .fg(out.theme.text_primary)
        .add_modifier(Modifier::BOLD);
    let input_style = Style::default().fg(out.theme.gray);

    for (key, choice) in map.iter().take(MAX_ITEMS) {
        if out.clipped {
            return;
        }
        let choice = unwrap_escaped(choice);
        let key = display_text_str(key, false).unwrap_or_else(|| "?".to_string());
        let prefix = format!("[{key}] ");
        let label = match choice {
            Value::String(label) => display_text_str(label, false),
            _ => display_text(field(choice, "label"), false),
        };
        match label {
            Some(label) => out.hanging(&prefix, key_style, &label, label_style),
            None => out.hanging(&prefix, key_style, "(no label)", dim(out)),
        }
        if let Some(input) = field(choice, "input").filter(|v| !v.is_null()) {
            out.indented(out.nest(), &input_requirement(input), input_style);
        }
    }
    note_more_items(out, map.len());
}

fn input_requirement(input: &Value) -> String {
    if field(input, "kind").and_then(Value::as_str) != Some("text") {
        return "↳ requires input in an unsupported format".to_string();
    }
    let mut text = String::from("↳ requires text");
    if let Some(name) = display_text(field(input, "name"), false) {
        text.push_str(&format!(" \"{name}\""));
    }
    let min = field(input, "minLength").and_then(Value::as_u64);
    let max = field(input, "maxLength").and_then(Value::as_u64);
    match (min, max) {
        (Some(min), Some(max)) if min > max => text.push_str(" (invalid length limits)"),
        (Some(min), Some(max)) if min == max => text.push_str(&format!(" (exactly {max} chars)")),
        (Some(min), Some(max)) => text.push_str(&format!(" ({min}–{max} chars)")),
        (Some(min), None) => text.push_str(&format!(" (at least {min} chars)")),
        (None, Some(max)) => text.push_str(&format!(" (up to {max} chars)")),
        (None, None) => {}
    }
    if let Some(prompt) = display_text(field(input, "prompt"), true) {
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
    field(block, "items")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
        .map(Vec::as_slice)
}

/// A sanitized, visible string field; `None` for anything else.
fn display_text(value: Option<&Value>, multiline: bool) -> Option<String> {
    display_text_str(unwrap_escaped(value?).as_str()?, multiline)
}

fn display_text_str(raw: &str, multiline: bool) -> Option<String> {
    let cleaned = clean(raw, multiline);
    let trimmed = cleaned.trim_end().trim_start_matches('\n');
    // Zero width covers text made only of invisible characters.
    if display_width(trimmed.trim()) == 0 {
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
            '\u{1b}' => {
                skip_csi(&mut chars);
                continue;
            }
            c if c.is_control() || is_unsafe_display_char(c) => continue,
            c => out.push(c),
        }
        count += 1;
    }
    out
}

/// After an ESC, drop the rest of a CSI sequence so captured terminal output does not
/// leave `[31m` residue behind.
fn skip_csi(chars: &mut Peekable<Chars<'_>>) {
    if chars.next_if_eq(&'[').is_none() {
        return;
    }
    while chars.next_if(|c| ('0'..='?').contains(c)).is_some() {}
    let _ = chars.next_if(|c| ('@'..='~').contains(c));
}

/// Columns `text` occupies when painted. Measured per grapheme with ratatui's own
/// segmentation, because summing `char` widths is wrong for emoji sequences.
fn display_width(text: &str) -> usize {
    if text.is_ascii() {
        return text.len();
    }
    let span = Span::raw(text);
    let mut total = 0usize;
    for grapheme in span.styled_graphemes(Style::default()) {
        total += grapheme.symbol.width();
    }
    total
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

/// Break at grapheme boundaries, preserving spacing. A glyph wider than the whole
/// width is replaced with `…` so no row can overflow.
fn hard_wrap(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;
    let span = Span::raw(text);
    for grapheme in span.styled_graphemes(Style::default()) {
        let mut symbol = grapheme.symbol;
        let mut symbol_w = symbol.width();
        if symbol_w > width {
            symbol = "…";
            symbol_w = 1;
        }
        if cur_w + symbol_w > width && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
        cur.push_str(symbol);
        cur_w += symbol_w;
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(presentation: Value, choices: Value) -> String {
        decision_lines(&presentation, &choices, 60, &Theme::current())
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn renders_summary_blocks_and_choice_metadata_without_the_raw_subject() {
        let out = text(
            json!({
                "schema": "pi-workflows.decision-presentation.v1",
                "summary": "Ship the release?",
                "subject": "RAW-SUBJECT",
                "blocks": [{ "kind": "paragraph", "text": "All checks passed." }],
            }),
            json!({ "rework": {
                "label": "Request changes",
                "input": { "kind": "text", "name": "reason", "prompt": "Why?", "minLength": 3, "maxLength": 20 }
            }}),
        );
        for expected in ["Ship the release?", "All checks passed.", "[rework] Request changes", "Why?"] {
            assert!(out.contains(expected), "missing {expected}: {out}");
        }
        assert!(!out.contains("RAW-SUBJECT"), "{out}");
    }

    #[test]
    fn unwraps_escaped_sentinels() {
        let out = text(
            json!({ "$escaped": { "summary": { "$escaped": "Wrapped summary" }, "blocks": [] } }),
            json!({ "$escaped": { "ok": { "label": "Fine" } } }),
        );
        assert!(out.contains("Wrapped summary") && out.contains("[ok] Fine"), "{out}");
    }
}
