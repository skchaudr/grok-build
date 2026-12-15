//! The board's lower pane: the highlighted session's timeline, chat and files, read off the index on a worker
//! and kept in step as the selection moves. A session on another machine is read from its events over ssh.

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;
use xai_grok_traces::{CallStat, ChatLine, EventRow, FileTouch, TraceIndex};

use super::board::split_at_width;
use super::stats::{duration_bar, fmt_ms, fmt_tokens, sparkline};
use super::clean_name;
use crate::theme::Theme;

/// A running session's data is read again this often.
const REFRESH: Duration = Duration::from_secs(2);
/// A running session on another machine: each read is an ssh round trip.
const REMOTE_REFRESH: Duration = Duration::from_secs(10);
/// Events read from another machine for one session.
const REMOTE_EVENTS: usize = 5000;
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
    let mut calls = index.call_stats(id, CALLS).unwrap_or_default();
    fill_empty(&index, id, &mut calls);
    Some(Data {
        calls,
        ctx: index.context_curve(id).unwrap_or_default().into_iter().map(|(_, c)| c).collect(),
        chat: index.chat_tail(id, 40).unwrap_or_default(),
        kids,
        files: index.file_touches(id).unwrap_or_default(),
    })
}

/// A session on another machine, from its events (`grok-traces events` there): its calls with their results'
/// errors and durations, its messages, and the files its read and edit tools named. Subagents are not listed.
pub(super) fn from_events(events: &[EventRow]) -> Data {
    const EDITS: [&str; 9] = ["Edit", "MultiEdit", "Write", "NotebookEdit", "edit", "write", "edit_file", "apply_patch", "str_replace"];
    const READS: [&str; 3] = ["Read", "read", "read_file"];
    let role = |e: &EventRow, r: &str| e.role.as_deref() == Some(r);
    let mut calls: Vec<CallStat> = Vec::new();
    let mut files: std::collections::HashMap<String, FileTouch> = std::collections::HashMap::new();
    let mut open: Vec<usize> = Vec::new();
    for e in events.iter().filter(|e| !e.noise) {
        if e.kind == "tool" && role(e, "tool") {
            let what = e.detail.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| e.preview.clone());
            let (edit, read) = (EDITS.contains(&e.title.as_str()), READS.contains(&e.title.as_str()));
            if let Some(path) = (edit || read).then(|| what.split_whitespace().next()).flatten() {
                let t = files.entry(path.to_string()).or_insert_with(|| FileTouch { path: path.to_string(), ..Default::default() });
                if edit { t.edits += 1 } else { t.reads += 1 }
            }
            open.push(calls.len());
            calls.push(CallStat {
                line: e.line,
                call_id: None,
                tool: e.title.clone(),
                what,
                ts: e.timestamp,
                duration_ms: e.duration_ms,
                is_error: e.is_error,
                context_tokens: None,
            });
        } else if role(e, "tool_result") && !open.is_empty() {
            // A result carries no id here: it answers the oldest call still open.
            let c = &mut calls[open.remove(0)];
            c.is_error |= e.is_error;
            c.duration_ms = c.duration_ms.or(e.duration_ms);
        }
    }
    let skip = calls.len().saturating_sub(CALLS);
    let chat: Vec<ChatLine> = events
        .iter()
        .filter(|e| !e.noise && e.kind == "message" && (role(e, "user") || role(e, "assistant")) && !e.preview.trim().is_empty())
        .map(|e| ChatLine { role: e.role.clone().unwrap_or_default(), text: e.preview.clone() })
        .collect();
    let chat = chat[chat.len().saturating_sub(40)..].to_vec();
    let mut files: Vec<FileTouch> = files.into_values().collect();
    files.sort_by(|a, b| b.edits.cmp(&a.edits).then(b.reads.cmp(&a.reads)).then(a.path.cmp(&b.path)));
    Data {
        calls: calls.split_off(skip),
        // Events carry no context size (input tokens leave the cache out): no curve rather than a wrong one.
        ctx: Vec::new(),
        chat,
        kids: Vec::new(),
        files,
    }
}

/// Calls the index holds no detail for (indexed before it read their arguments): what their own line says,
/// re-read once per call and kept, so a running session's 2s refresh does not read them again. A line that now
/// reads as bookkeeping (Claude's `tools-used` list, once indexed as a call named "Tool") is no call: dropped.
fn fill_empty(index: &TraceIndex, id: &str, calls: &mut Vec<CallStat>) {
    type Seen = std::sync::Mutex<std::collections::HashMap<(String, i64), Option<String>>>;
    static SEEN: std::sync::OnceLock<Seen> = std::sync::OnceLock::new();
    let Ok(mut seen) = SEEN.get_or_init(Default::default).lock() else { return };
    calls.retain_mut(|c| {
        if !c.what.trim().is_empty() {
            return true;
        }
        let what = seen.entry((id.to_string(), c.line)).or_insert_with(|| {
            let raw = index.raw_line(id, c.line).ok().flatten();
            match raw.and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok()) {
                Some(v) => {
                    let e = xai_grok_traces::normalize::normalize(&v);
                    (!e.noise).then(|| e.detail.unwrap_or_default())
                }
                None => Some(String::new()),
            }
        });
        match what {
            Some(w) => {
                c.what = w.clone();
                true
            }
            None => false,
        }
    });
}

pub(super) struct Inspector {
    pub screen: Screen,
    id: Option<String>,
    data: Option<Data>,
    fetched: Option<Instant>,
    rx: Option<mpsc::Receiver<(String, Result<Data, String>)>>,
    scroll: usize,
    /// Why the last read failed (the index, or ssh to the row's machine).
    failed: Option<String>,
}

impl Inspector {
    pub(super) fn new(screen: Screen) -> Self {
        Self { screen, id: None, data: None, fetched: None, rx: None, scroll: 0, failed: None }
    }

    /// Re-key on the highlighted session: collect a finished read, start the next when the row changed or is due.
    /// `remote`: the ssh target of the row's machine, read over ssh instead of the local index. True when
    /// something new arrived.
    pub(super) fn follow(&mut self, id: &str, running: bool, remote: Option<String>, db: Option<&Path>) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.rx
            && let Ok((got, data)) = rx.try_recv()
        {
            self.rx = None;
            if self.id.as_deref() == Some(got.as_str()) {
                match data {
                    Ok(d) => {
                        self.data = Some(d);
                        self.failed = None;
                    }
                    // A refresh that fails keeps what was read; only a first read says why.
                    Err(e) => self.failed = Some(e),
                }
                changed = true;
            }
        }
        if self.id.as_deref() != Some(id) {
            self.id = Some(id.to_string());
            self.data = None;
            self.failed = None;
            self.fetched = None;
            self.scroll = 0;
            changed = true;
        }
        let every = if remote.is_some() { REMOTE_REFRESH } else { REFRESH };
        let due = self.fetched.is_none_or(|t| running && t.elapsed() >= every);
        if !due || self.rx.is_some() {
            return changed;
        }
        let (tx, rx) = mpsc::channel();
        let id = id.to_string();
        match (remote, db) {
            (Some(target), _) => {
                std::thread::spawn(move || {
                    let q = xai_grok_traces::remote::EventQuery { include_noise: false, limit: REMOTE_EVENTS };
                    let data = xai_grok_traces::remote::fetch_events(&target, xai_grok_traces::remote::remote_id(&target, &id), &q)
                        .map(|events| from_events(&events))
                        .map_err(|e| e.to_string());
                    let _ = tx.send((id, data));
                });
            }
            (None, Some(db)) => {
                let db = db.to_path_buf();
                std::thread::spawn(move || {
                    let data = load(&db, &id).ok_or_else(|| "the trace index could not be read".to_string());
                    let _ = tx.send((id, data));
                });
            }
            (None, None) => {
                // A row on a machine with no ssh target, or no index here.
                self.fetched = Some(Instant::now());
                self.failed = Some("nothing here can read it (no index, or no ssh target for its machine)".into());
                return true;
            }
        }
        self.fetched = Some(Instant::now());
        self.rx = Some(rx);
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
            let msg = match &self.failed {
                Some(e) => format!("Could not read it: {e}"),
                None if self.id.is_none() => "Select a session.".into(),
                None => "Reading…".into(),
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
    let tool_w = d.calls.iter().map(|c| c.tool.width()).max().unwrap_or(4).clamp(4, 14);
    // time, tool, the command (a fifth of the line), then the bar with its duration right after it.
    let what_w = (w / 5).max(12);
    let dur_w = 8;
    let bar_w = w.saturating_sub(5 + 2 + tool_w + 2 + what_w + 2 + dur_w).max(4);
    for c in &d.calls {
        let time = c.ts.map_or("     ".to_string(), clock);
        let tool = split_at_width(&c.tool, tool_w).0;
        let (what, _) = split_at_width(&c.what, what_w);
        let dur = c.duration_ms.map_or(String::new(), fmt_ms);
        let color = tool_color(&c.tool, theme);
        let bar = duration_bar(c.duration_ms, max, bar_w).trim_end().to_string();
        let mut spans = vec![
            Span::styled(time, dim),
            Span::raw("  "),
            Span::styled(format!("{tool:<tool_w$}"), Style::default().fg(color).add_modifier(Modifier::BOLD)),
            Span::raw("  "),
            Span::styled(format!("{what:<what_w$}"), Style::default().fg(theme.text_secondary)),
            Span::raw("  "),
            Span::styled(bar, Style::default().fg(color)),
            Span::styled(format!(" {dur}"), dim),
        ];
        if c.is_error {
            spans.push(Span::styled(" ✗", Style::default().fg(theme.accent_error).add_modifier(Modifier::BOLD)));
        }
        out.push(Line::from(spans));
    }
    out
}

/// One colour per tool, so a run of the same tool reads as a block: shell, reads, edits, agents, searches, the web.
pub(super) fn tool_color(tool: &str, theme: &Theme) -> ratatui::style::Color {
    let t = tool.to_ascii_lowercase();
    let t = t.rsplit("__").next().unwrap_or(&t);
    match t {
        "bash" | "shell" | "exec" | "exec_command" | "run_terminal_cmd" | "codemode" | "awaitshell" => theme.path,
        "read" | "read_file" | "view" | "notebookread" => theme.warning,
        "edit" | "multiedit" | "write" | "notebookedit" | "apply_patch" | "str_replace" | "edit_file" | "write_file" => theme.accent_success,
        "agent" | "task" | "subagent" | "taskstop" | "taskoutput" | "sendmessage" | "skill" | "workflow" => theme.accent_assistant,
        "grep" | "glob" | "search" | "rg" | "find" | "toolsearch" | "codebase_search" | "grep_search" | "list_dir" | "ls" => theme.running,
        "webfetch" | "websearch" | "web_search" | "fetch" => theme.link_fg,
        _ => theme.gray_bright,
    }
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
    fn the_command_gets_a_fifth_and_the_bar_ends_in_its_duration() {
        let d = Data {
            calls: vec![
                CallStat { tool: "Bash".into(), what: "cargo build -p xai-grok-pager-bin --release".into(), duration_ms: Some(60_000), ..Default::default() },
                CallStat { tool: "Read".into(), what: "src/lib.rs".into(), duration_ms: Some(300), ..Default::default() },
            ],
            ..Default::default()
        };
        let theme = Theme::current();
        let lines = timeline(&d, 150, &theme);
        let text = |l: &Line| l.spans.iter().map(|s| s.content.as_ref()).collect::<String>();
        let slow = text(&lines[1]);
        let col = |pat: char| slow.chars().position(|c| c == pat).unwrap();
        let (cmd_at, bar_at) = (col('c'), col('█'));
        assert!(bar_at - cmd_at <= 150 / 5 + 3, "the command gets about a fifth: {slow}");
        assert!(slow.contains("* 1m00s"), "the duration follows the bar: {slow}");
        assert!(slow.trim_end().chars().count() > 140, "the slowest bar fills the line: {slow}");
        let fast = text(&lines[2]);
        let before = fast.trim_end().trim_end_matches("300ms").trim_end().chars().last();
        assert!(before.is_some_and(|c| ('█'..='▏').contains(&c)), "a short bar, its duration right after: {fast}");
        assert_ne!(lines[1].spans[2].style.fg, lines[2].spans[2].style.fg, "Bash and Read differ in colour");
        assert_eq!(lines[1].spans[2].style.fg, lines[1].spans[6].style.fg, "the bar takes its tool's colour");
    }

    #[test]
    fn files_list_edited_ones_with_their_counts() {
        let d = Data { files: vec![FileTouch { path: "/a/b.rs".into(), edits: 2, reads: 1 }], ..Default::default() };
        let text: String = files(&d, 60, &Theme::current())[1].spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.contains("edit 2 · read 1"), "{text}");
    }

    #[test]
    fn a_remote_row_with_no_ssh_target_says_why() {
        let mut i = Inspector::new(Screen::Timeline);
        i.follow("host:abc", false, None, None);
        assert!(i.rx.is_none() && i.data.is_none());
        let text: String = i.lines(60, &Theme::current())[0].spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(text.contains("no ssh target"), "{text}");
    }

    fn ev(line: i64, kind: &str, role: &str, title: &str, text: &str) -> EventRow {
        EventRow {
            line,
            event_type: String::new(),
            kind: kind.into(),
            role: Some(role.into()),
            title: title.into(),
            preview: text.into(),
            timestamp: Some(line * 1000),
            duration_ms: None,
            input_tokens: None,
            output_tokens: None,
            turn: None,
            step: None,
            depth: 0,
            model: None,
            is_error: false,
            noise: false,
            detail: None,
            intent: None,
        }
    }

    #[test]
    fn a_remote_sessions_events_give_its_calls_chat_and_files() {
        let mut edit = ev(2, "tool", "tool", "Edit", "");
        edit.detail = Some("/w/src/p.rs".into());
        let mut failed = ev(3, "tool", "tool_result", "", "boom");
        failed.is_error = true;
        failed.duration_ms = Some(1500);
        let mut noise = ev(4, "tool", "tool", "Tool", "");
        noise.noise = true;
        let d = from_events(&[ev(1, "message", "user", "", "fix the parser"), edit, failed, noise, ev(5, "message", "assistant", "", "patched it")]);
        assert_eq!(d.calls.len(), 1, "bookkeeping is no call");
        let c = &d.calls[0];
        assert_eq!((c.tool.as_str(), c.what.as_str(), c.is_error, c.duration_ms), ("Edit", "/w/src/p.rs", true, Some(1500)));
        assert_eq!(d.chat.iter().map(|l| (l.role.as_str(), l.text.as_str())).collect::<Vec<_>>(), [("user", "fix the parser"), ("assistant", "patched it")]);
        assert_eq!(d.files, vec![FileTouch { path: "/w/src/p.rs".into(), edits: 1, reads: 0 }]);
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
