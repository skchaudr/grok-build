//! The board's lower pane: the highlighted session's timeline, chat and files, read off the index on a worker
//! and kept in step as the selection moves. Local sessions only: a remote row's index is on its own machine.

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;
use xai_grok_traces::{CallStat, ChatLine, FileTouch, TraceIndex};

use super::board::split_at_width;
use super::stats::{duration_bar, fmt_ms, fmt_tokens, sparkline};
use super::clean_name;
use crate::theme::Theme;

/// A running session's data is read again this often.
const REFRESH: Duration = Duration::from_secs(2);
const CALLS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Timeline,
    Chat,
    Files,
}

impl Screen {
    pub fn next(self) -> Self {
        match self {
            Self::Timeline => Self::Chat,
            Self::Chat => Self::Files,
            Self::Files => Self::Timeline,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Timeline => "Timeline",
            Self::Chat => "Chat",
            Self::Files => "Files",
        }
    }
}

#[derive(Default)]
pub(super) struct Data {
    calls: Vec<CallStat>,
    ctx: Vec<i64>,
    chat: Vec<ChatLine>,
    kids: Vec<(String, &'static str)>,
    files: Vec<FileTouch>,
}

fn load(db: &Path, id: &str) -> Option<Data> {
    let index = TraceIndex::open(db).ok()?;
    let kids = index
        .children(id)
        .unwrap_or_default()
        .iter()
        .map(|k| (clean_name(k), if k.status == xai_grok_traces::Status::Active { "running" } else if k.failed { "failed" } else { "done" }))
        .collect();
    Some(Data {
        calls: index.call_stats(id, CALLS).unwrap_or_default(),
        ctx: index.context_curve(id).unwrap_or_default().into_iter().map(|(_, c)| c).collect(),
        chat: index.chat_tail(id, 40).unwrap_or_default(),
        kids,
        files: index.file_touches(id).unwrap_or_default(),
    })
}

pub(super) struct Inspector {
    pub screen: Screen,
    id: Option<String>,
    data: Option<Data>,
    fetched: Option<Instant>,
    rx: Option<mpsc::Receiver<(String, Option<Data>)>>,
    scroll: usize,
    /// The row has no local index to read.
    remote: bool,
}

impl Inspector {
    pub(super) fn new(screen: Screen) -> Self {
        Self { screen, id: None, data: None, fetched: None, rx: None, scroll: 0, remote: false }
    }

    /// Re-key on the highlighted session: collect a finished read, start the next when the row changed or is due.
    /// True when something new arrived.
    pub(super) fn follow(&mut self, id: &str, running: bool, remote: bool, db: Option<&Path>) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.rx
            && let Ok((got, data)) = rx.try_recv()
        {
            self.rx = None;
            if self.id.as_deref() == Some(got.as_str()) {
                self.data = data;
                changed = true;
            }
        }
        if self.id.as_deref() != Some(id) {
            self.id = Some(id.to_string());
            self.data = None;
            self.fetched = None;
            self.scroll = 0;
            changed = true;
        }
        self.remote = remote;
        let due = self.fetched.is_none_or(|t| running && t.elapsed() >= REFRESH);
        if due && self.rx.is_none() && !remote && let Some(db) = db {
            self.fetched = Some(Instant::now());
            let (tx, rx) = mpsc::channel();
            let (db, id) = (db.to_path_buf(), id.to_string());
            std::thread::spawn(move || {
                let data = load(&db, &id);
                let _ = tx.send((id, data));
            });
            self.rx = Some(rx);
        }
        changed
    }

    /// Nothing is highlighted: say so under the tab line.
    pub(super) fn render_empty(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        self.id = None;
        self.data = None;
        self.render(buf, area, theme);
    }

    /// Positive reads toward the top of the screen (older calls, earlier files).
    pub(super) fn scroll_by(&mut self, up: isize) {
        let delta = if self.screen == Screen::Files { -up } else { up };
        self.scroll = self.scroll.saturating_add_signed(delta);
    }

    fn lines(&self, w: usize, theme: &Theme) -> Vec<Line<'static>> {
        let dim = theme.dim();
        let Some(d) = &self.data else {
            let msg = if self.remote {
                "Not read for sessions on another machine."
            } else if self.id.is_none() {
                "Select a session."
            } else {
                "Reading…"
            };
            return vec![Line::from(Span::styled(msg, dim))];
        };
        match self.screen {
            Screen::Timeline => timeline(d, w, theme),
            Screen::Chat => chat(d, w, theme),
            Screen::Files => files(d, w, theme),
        }
    }

    /// The tab line and the screen under it, in `area`.
    pub(super) fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        if area.height < 2 || area.width < 20 {
            return;
        }
        let bg = theme.bg_base;
        let mut tabs = vec![Span::styled("─ ", Style::default().fg(theme.selection_border).bg(bg))];
        for s in [Screen::Timeline, Screen::Chat, Screen::Files] {
            let style = if s == self.screen {
                Style::default().fg(theme.accent_user).bg(bg).add_modifier(Modifier::BOLD)
            } else {
                theme.dim().bg(bg)
            };
            tabs.push(Span::styled(format!(" {} ", s.name()), style));
        }
        let used: usize = tabs.iter().map(|s| s.content.width()).sum();
        tabs.push(Span::styled("─".repeat((area.width as usize).saturating_sub(used)), Style::default().fg(theme.selection_border).bg(bg)));
        buf.set_line(area.x, area.y, &Line::from(tabs), area.width);
        let body = Rect::new(area.x, area.y + 1, area.width, area.height - 1);
        let mut lines = self.lines(body.width as usize, theme);
        // Pin the Timeline summary/CTX header above the tail-scrolled call rows so it stays visible.
        let (pinned, scroll_area) = if self.screen == Screen::Timeline
            && self.data.as_ref().is_some_and(|d| !d.calls.is_empty())
            && body.height >= 2
            && !lines.is_empty()
        {
            let head = lines.remove(0);
            (Some(head), Rect::new(body.x, body.y + 1, body.width, body.height - 1))
        } else {
            (None, body)
        };
        if let Some(head) = pinned {
            buf.set_line(body.x, body.y, &head, body.width);
        }
        let h = scroll_area.height as usize;
        let max = lines.len().saturating_sub(h);
        self.scroll = self.scroll.min(max);
        // Timeline and chat sit at the tail (newest last); files start at the top.
        let tail = self.screen != Screen::Files;
        let start = if tail { max - self.scroll } else { self.scroll };
        for (i, line) in lines.into_iter().skip(start).take(h).enumerate() {
            buf.set_line(scroll_area.x, scroll_area.y + i as u16, &line, scroll_area.width);
        }
    }
}

fn clock(ms: i64) -> String {
    use chrono::{Local, TimeZone};
    Local.timestamp_millis_opt(ms).single().map_or_else(|| "  :  ".into(), |t| t.format("%H:%M").to_string())
}

fn timeline(d: &Data, w: usize, theme: &Theme) -> Vec<Line<'static>> {
    let dim = theme.dim();
    if d.calls.is_empty() {
        return vec![Line::from(Span::styled("No tool calls.", dim))];
    }
    let total: i64 = d.calls.iter().filter_map(|c| c.duration_ms).sum();
    let errors = d.calls.iter().filter(|c| c.is_error).count();
    let mut head = format!("{} calls · {} · {} errors", d.calls.len(), fmt_ms(total), errors);
    if let Some(last) = d.ctx.last() {
        head.push_str(&format!(" · ctx {} {}", sparkline(&d.ctx, 16), fmt_tokens(*last)));
    }
    let mut out = vec![Line::from(Span::styled(split_at_width(&head, w).0, dim))];
    let max = d.calls.iter().filter_map(|c| c.duration_ms).max().unwrap_or(0);
    let bar_w = if w >= 70 { 14 } else { 8 };
    let tool_w = 10;
    let fixed = 5 + 2 + tool_w + 2 + bar_w + 1 + 7;
    let what_w = w.saturating_sub(fixed + 2);
    for c in &d.calls {
        let time = c.ts.map_or("     ".to_string(), clock);
        let tool = split_at_width(&c.tool, tool_w).0;
        let (what, _) = split_at_width(&c.what, what_w);
        let dur = c.duration_ms.map_or(String::new(), fmt_ms);
        let color = if c.is_error { theme.accent_error } else { theme.text_primary };
        out.push(Line::from(vec![
            Span::styled(time, dim),
            Span::raw("  "),
            Span::styled(format!("{tool:<tool_w$}"), Style::default().fg(color)),
            Span::raw("  "),
            Span::styled(format!("{what:<what_w$}"), dim),
            Span::raw(" "),
            Span::styled(duration_bar(c.duration_ms, max, bar_w), Style::default().fg(if c.is_error { theme.accent_error } else { theme.accent_tool })),
            Span::styled(format!(" {dur:>6}"), dim),
        ]));
    }
    out
}

fn chat(d: &Data, w: usize, theme: &Theme) -> Vec<Line<'static>> {
    let dim = theme.dim();
    let mut out = Vec::new();
    for m in &d.chat {
        let (mark, style) = if m.role == "user" {
            ("› ", Style::default().fg(theme.accent_user).add_modifier(Modifier::BOLD))
        } else {
            ("  ", Style::default().fg(theme.text_primary))
        };
        out.push(Line::from(vec![Span::styled(mark, style), Span::styled(split_at_width(&m.text, w.saturating_sub(2)).0, style)]));
    }
    if out.is_empty() {
        out.push(Line::from(Span::styled("No messages.", dim)));
    }
    if !d.kids.is_empty() {
        out.push(Line::from(Span::styled(format!("Subagents {}", d.kids.len()), dim.add_modifier(Modifier::BOLD))));
        for (name, state) in &d.kids {
            out.push(Line::from(vec![
                Span::styled("  ", dim),
                Span::styled(split_at_width(name, w.saturating_sub(14)).0, Style::default().fg(theme.text_primary)),
                Span::styled(format!(" · {state}"), dim),
            ]));
        }
    }
    out
}

fn files(d: &Data, w: usize, theme: &Theme) -> Vec<Line<'static>> {
    let dim = theme.dim();
    if d.files.is_empty() {
        return vec![Line::from(Span::styled("No files read or edited.", dim))];
    }
    let edited = d.files.iter().filter(|f| f.edits > 0).count();
    let mut out = vec![Line::from(Span::styled(format!("{} files · {edited} edited", d.files.len()), dim))];
    for f in &d.files {
        let tail = match (f.edits, f.reads) {
            (0, r) => format!("read {r}"),
            (e, 0) => format!("edit {e}"),
            (e, r) => format!("edit {e} · read {r}"),
        };
        // The end of a long path is the part that tells files apart.
        let room = w.saturating_sub(tail.width() + 3);
        let path = if f.path.width() > room {
            let cut: String = f.path.chars().rev().take(room.saturating_sub(1)).collect::<Vec<_>>().into_iter().rev().collect();
            format!("…{cut}")
        } else {
            f.path.clone()
        };
        let pad = w.saturating_sub(path.width() + tail.width());
        let color = if f.edits > 0 { theme.accent_tool } else { theme.text_primary };
        out.push(Line::from(vec![Span::styled(path, Style::default().fg(color)), Span::raw(" ".repeat(pad)), Span::styled(tail, dim)]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(tool: &str, ms: Option<i64>, err: bool) -> CallStat {
        CallStat { tool: tool.into(), what: "x".into(), duration_ms: ms, is_error: err, ..Default::default() }
    }

    #[test]
    fn the_timeline_heads_with_calls_errors_and_context() {
        let d = Data { calls: vec![call("Bash", Some(1200), false), call("Read", Some(40), true)], ctx: vec![1000, 5000, 132_000], ..Default::default() };
        let lines = timeline(&d, 100, &Theme::current());
        let head: String = lines[0].spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(head.contains("2 calls") && head.contains("1 errors") && head.contains("132k"), "{head}");
        assert_eq!(lines.len(), 3);
        let slow: String = lines[1].spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(slow.contains('*'), "the slowest call is starred: {slow}");
    }

    #[test]
    fn timeline_header_with_ctx_stays_pinned_when_scrolled_to_tail() {
        let mut i = Inspector::new(Screen::Timeline);
        i.id = Some("s1".into());
        i.data = Some(Data {
            calls: (0..20)
                .map(|n| CallStat { tool: "Bash".into(), what: format!("cmd-{n:02}"), duration_ms: Some(100), ..Default::default() })
                .collect(),
            ctx: vec![10_000, 60_000, 132_000],
            ..Default::default()
        });
        let area = Rect::new(0, 0, 100, 6);
        let mut buf = Buffer::empty(area);
        i.render(&mut buf, area, &Theme::current());
        let row = |y: u16| (0..100u16).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>();
        let header = row(1);
        assert!(header.contains("20 calls") && header.contains("132k"), "pinned header missing on row 1: {header}");
        let bottom = row(5);
        assert!(bottom.contains("cmd-19"), "tail call should still be visible at bottom: {bottom}");
    }

    #[test]
    fn files_list_edited_ones_with_their_counts() {
        let d = Data { files: vec![FileTouch { path: "/a/b.rs".into(), edits: 2, reads: 1 }], ..Default::default() };
        let text: String = files(&d, 60, &Theme::current())[1].spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.contains("edit 2 · read 1"), "{text}");
    }

    #[test]
    fn a_remote_row_says_so_instead_of_reading() {
        let mut i = Inspector::new(Screen::Timeline);
        i.follow("host:abc", false, true, None);
        assert!(i.rx.is_none() && i.data.is_none());
        let text: String = i.lines(60, &Theme::current())[0].spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.contains("another machine"));
    }

    #[test]
    fn a_real_index_gives_calls_chat_subagents_and_files() {
        let tmp = tempfile::tempdir().unwrap();
        let proj = tmp.path().join("claude/-w");
        std::fs::create_dir_all(&proj).unwrap();
        let id = "11111111-2222-3333-4444-555555555555";
        let lines = [
            r#"{"type":"user","timestamp":"2026-10-01T00:00:01Z","cwd":"/w","message":{"role":"user","content":"fix the parser"}}"#,
            r#"{"type":"assistant","timestamp":"2026-10-01T00:00:02Z","message":{"role":"assistant","model":"claude-opus-5-5","content":[{"type":"tool_use","id":"t1","name":"Edit","input":{"file_path":"/w/src/p.rs","old_string":"a","new_string":"b"}}]}}"#,
            r#"{"type":"user","timestamp":"2026-10-01T00:00:04Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"boom","is_error":true}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-10-01T00:00:05Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"t2","name":"Read","input":{"file_path":"/w/src/p.rs"}}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-10-01T00:00:06Z","message":{"role":"assistant","content":"patched"}}"#,
        ];
        std::fs::write(proj.join(format!("{id}.jsonl")), lines.join("\n") + "\n").unwrap();
        let roots = [xai_grok_traces::Root {
            id: "claude-projects".into(),
            source: "claude".into(),
            path: tmp.path().join("claude"),
            format: xai_grok_traces::Format::Jsonl,
            file_name: None,
        }];
        let db = tmp.path().join("idx/t.sqlite");
        let mut index = TraceIndex::open(&db).unwrap();
        index.scan(&roots).unwrap();
        let row = index.list_sessions(&xai_grok_traces::SessionFilter::default()).unwrap().into_iter().next().unwrap();
        let d = load(&db, &row.id).unwrap();
        assert_eq!(d.calls.iter().map(|c| c.tool.as_str()).collect::<Vec<_>>(), ["Edit", "Read"], "{:?}", d.calls);
        assert!(d.calls[0].is_error, "the paired result's error shows on the call: {:?}", d.calls);
        assert!(d.chat.iter().any(|m| m.role == "user" && m.text.contains("fix the parser")), "{:?}", d.chat);
        assert!(d.files.iter().any(|f| f.path == "src/p.rs" && f.edits == 1 && f.reads == 1), "{:?}", d.files);
    }
}
