//! What the deck reads from a call's raw line (its full command, its edit), and the worker that reads the index
//! for hooks, titles and the stats band. The rows themselves stay in the parent.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use serde_json::{Map, Value};
use unicode_width::UnicodeWidthStr;
use xai_grok_traces::{FileTouch, HookRun, TraceIndex};

use crate::scrollback::blocks::tool::{DiffRenderConfig, render_diff_hunks_highlighted};
use crate::theme::Theme;

/// Shell lines a call row shows before `… +N lines`.
pub(super) const CMD_LINES: usize = 6;
/// Diff lines an opened edit shows before `… +N lines`.
pub(super) const DIFF_LINES: usize = 60;
/// Raw lines read per frame for commands and edits; the rest follow on the next frames.
pub(super) const READS_PER_FRAME: usize = 24;

const ID_KEYS: [&str; 4] = ["id", "toolCallId", "tool_use_id", "callId"];
const PATH_KEYS: [&str; 4] = ["file_path", "path", "filePath", "file"];
const OLD_KEYS: [&str; 5] = ["old_string", "oldText", "old_str", "oldString", "old_text"];
const NEW_KEYS: [&str; 5] = ["new_string", "newText", "new_str", "newString", "new_text"];

/// Tools whose input is a change to a file.
pub(super) fn is_edit(tool: &str) -> bool {
    matches!(
        tool.to_ascii_lowercase().as_str(),
        "edit" | "multiedit" | "write" | "edit_file" | "str_replace" | "str_replace_based_edit_tool" | "str_replace_editor" | "apply_patch" | "write_file"
    )
}

fn str_of<'a>(o: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| o.get(*k)?.as_str())
}

/// The object that is the call `call_id` (Claude `tool_use`, Pi `toolCall`), else the whole line.
fn call_object<'a>(v: &'a Value, call_id: Option<&str>) -> &'a Value {
    fn find<'a>(v: &'a Value, id: &str, depth: usize) -> Option<&'a Value> {
        if depth > 8 {
            return None;
        }
        match v {
            Value::Object(o) => {
                if ID_KEYS.iter().any(|k| o.get(*k).and_then(Value::as_str) == Some(id)) && (o.contains_key("input") || o.contains_key("arguments") || o.contains_key("rawInput")) {
                    return Some(v);
                }
                o.values().find_map(|c| find(c, id, depth + 1))
            }
            Value::Array(a) => a.iter().find_map(|c| find(c, id, depth + 1)),
            _ => None,
        }
    }
    call_id.and_then(|id| find(v, id, 0)).unwrap_or(v)
}

/// Depth-first first object under `v` that `pick` accepts.
fn first_object<T>(v: &Value, depth: usize, pick: &dyn Fn(&Map<String, Value>) -> Option<T>) -> Option<T> {
    if depth > 8 {
        return None;
    }
    match v {
        Value::Object(o) => pick(o).or_else(|| o.values().find_map(|c| first_object(c, depth + 1, pick))),
        Value::Array(a) => a.iter().find_map(|c| first_object(c, depth + 1, pick)),
        _ => None,
    }
}

/// A shell call's full command from its raw line: Claude `input.command`, Pi `arguments.command`, grok `rawInput.command`.
pub(super) fn call_command(raw: &str, call_id: Option<&str>) -> Option<String> {
    let v: Value = serde_json::from_str(raw).ok()?;
    let found = first_object(call_object(&v, call_id), 0, &|o| {
        let c = o.get("command").or_else(|| o.get("cmd"))?;
        match c {
            Value::String(s) => Some(s.clone()),
            Value::Array(a) => Some(a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
            _ => None,
        }
    })?;
    Some(found).filter(|c| !c.trim().is_empty())
}

/// A change to one file: `(old, new)` pairs (one for Edit, several for MultiEdit, `("", content)` for Write).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct EditInput {
    pub path: String,
    pub edits: Vec<(String, String)>,
}

impl EditInput {
    /// `(added, removed)` lines.
    pub fn counts(&self) -> (usize, usize) {
        use similar::ChangeTag;
        let mut n = (0, 0);
        for (old, new) in &self.edits {
            for h in xai_grok_pager_diff::diff_hunks_from_strings(old, new, 1) {
                for l in &h {
                    match l.tag {
                        ChangeTag::Insert => n.0 += 1,
                        ChangeTag::Delete => n.1 += 1,
                        ChangeTag::Equal => {}
                    }
                }
            }
        }
        n
    }

    /// The change as a unified diff (`y` in the deck).
    pub fn diff_text(&self) -> String {
        use similar::ChangeTag;
        let mut out = format!("--- {0}\n+++ {0}\n", self.path);
        for (old, new) in &self.edits {
            for h in xai_grok_pager_diff::diff_hunks_from_strings(old, new, 1) {
                out.push_str("@@\n");
                for l in &h {
                    out.push(match l.tag {
                        ChangeTag::Insert => '+',
                        ChangeTag::Delete => '-',
                        ChangeTag::Equal => ' ',
                    });
                    out.push_str(l.text.trim_end_matches('\n'));
                    out.push('\n');
                }
            }
        }
        out
    }
}

/// The edit a call's raw line holds. Claude `input.{file_path, old_string, new_string}` (MultiEdit `edits[]`, Write `content`),
/// Pi `arguments.{path, oldText, newText}`, grok `rawInput.{path, old_str, new_str}`.
pub(super) fn edit_input(raw: &str, call_id: Option<&str>) -> Option<EditInput> {
    let v: Value = serde_json::from_str(raw).ok()?;
    first_object(call_object(&v, call_id), 0, &|o| {
        let path = str_of(o, &PATH_KEYS)?.to_string();
        let pair = |o: &Map<String, Value>| Some((str_of(o, &OLD_KEYS).unwrap_or_default().to_string(), str_of(o, &NEW_KEYS)?.to_string()));
        if let Some(list) = o.get("edits").and_then(Value::as_array) {
            let edits: Vec<_> = list.iter().filter_map(|e| pair(e.as_object()?)).collect();
            return Some(EditInput { path, edits }).filter(|e| !e.edits.is_empty());
        }
        if let Some(p) = pair(o) {
            return Some(EditInput { path, edits: vec![p] });
        }
        // Write: the whole file is new.
        let content = o.get("content").and_then(Value::as_str)?;
        Some(EditInput { path, edits: vec![(String::new(), content.to_string())] })
    })
}

/// An edit as grok's highlighted diff lines at `width`: line numbers, syntax colour, and the add/remove bands.
pub(super) fn diff_lines(edit: &EditInput, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let config = DiffRenderConfig { indent: false, ..Default::default() };
    let mut out: Vec<Line<'static>> = Vec::new();
    for (old, new) in &edit.edits {
        let hunks = xai_grok_pager_diff::diff_hunks_from_strings(old, new, 1);
        for o in render_diff_hunks_highlighted(&hunks, Path::new(&edit.path), theme, width.min(u16::MAX as usize) as u16, &config) {
            let mut line = o.line;
            if let Some(bg) = o.background {
                paint_from(&mut line, o.gutter_span_count, bg, width);
            }
            out.push(line);
        }
    }
    out
}

/// `bg` behind the spans from `from` on, padded to `width`, as the scrollback's diff band.
fn paint_from(line: &mut Line<'static>, from: usize, bg: Color, width: usize) {
    for s in line.spans.iter_mut().skip(from) {
        s.style = s.style.bg(bg);
    }
    let used = line.width();
    if used < width {
        line.spans.push(Span::styled(" ".repeat(width - used), Style::default().bg(bg)));
    }
}

// ---- the worker ----

/// What the stats band reads from the index.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct DeckData {
    /// `(line, context tokens)` over the session.
    pub ctx: Vec<(i64, i64)>,
    pub files: Vec<FileTouch>,
}

pub(super) type CallKey = (String, i64);

pub(super) enum Job {
    Hooks { key: CallKey, call_id: Option<String>, tool: String },
    Stats { id: String },
    Title { id: String },
}

pub(super) enum Done {
    Hooks(CallKey, Vec<HookRun>),
    Stats(DeckData),
    Title(String, String),
}

/// A thread with its own handle on the index, answering [`Job`]s in order.
pub(super) struct Worker {
    tx: mpsc::Sender<Job>,
    rx: mpsc::Receiver<Done>,
}

impl Worker {
    pub fn spawn(db: PathBuf) -> Self {
        let (tx, jobs) = mpsc::channel::<Job>();
        let (done, rx) = mpsc::channel::<Done>();
        std::thread::spawn(move || {
            let Ok(index) = TraceIndex::open_with(&db, Some(std::time::Duration::from_secs(2))) else { return };
            while let Ok(job) = jobs.recv() {
                let out = match job {
                    Job::Hooks { key, call_id, tool } => Done::Hooks(key.clone(), index.hook_runs(&key.0, call_id.as_deref(), key.1, &tool).unwrap_or_default()),
                    Job::Stats { id } => Done::Stats(DeckData { ctx: index.context_curve(&id).unwrap_or_default(), files: index.file_touches(&id).unwrap_or_default() }),
                    Job::Title { id } => {
                        let title = index.session(&id).ok().flatten().map(|r| crate::views::traces_modal::clean_name(&r)).unwrap_or_default();
                        Done::Title(id, title)
                    }
                };
                if done.send(out).is_err() {
                    break;
                }
            }
        });
        Self { tx, rx }
    }

    pub fn send(&self, job: Job) -> bool {
        self.tx.send(job).is_ok()
    }

    pub fn drain(&self) -> Vec<Done> {
        self.rx.try_iter().collect()
    }
}

// ---- stats ----

/// `412M`, `1.2G`.
pub(super) fn fmt_bytes(b: u64) -> String {
    const M: f64 = 1024.0 * 1024.0;
    let m = b as f64 / M;
    if m >= 1024.0 { format!("{:.1}G", m / 1024.0) } else { format!("{m:.0}M") }
}

/// The slowest call's `(row index, ms)` and the total of all calls' durations.
pub(super) fn timings(durations: impl Iterator<Item = (usize, i64)>) -> (Option<(usize, i64)>, i64) {
    let mut slow: Option<(usize, i64)> = None;
    let mut total = 0;
    for (i, ms) in durations {
        total += ms;
        if slow.is_none_or(|(_, m)| ms > m) {
            slow = Some((i, ms));
        }
    }
    (slow, total)
}

/// Hook counts and time for a call: `3 hooks 42ms`, or `1 hook 7ms`.
pub(super) fn hook_badge(runs: &[HookRun]) -> Option<(String, bool)> {
    if runs.is_empty() {
        return None;
    }
    let (n, ms, failed) = xai_grok_traces::hook_summary(runs);
    let word = if n == 1 { "hook" } else { "hooks" };
    Some((format!("{n} {word} {ms}ms"), failed))
}

/// Per-hook lines for an opened call: `✓ name (12ms)` / `✗ name exit 1 (40ms)`, as `(text, ok)`.
pub(super) fn hook_rows(runs: &[HookRun]) -> Vec<(String, bool)> {
    runs.iter()
        .map(|r| {
            let ms = r.ms.map(|m| format!(" ({m}ms)")).unwrap_or_default();
            let exit = r.exit_code.filter(|c| *c != 0 && !r.ok).map(|c| format!(" exit {c}")).unwrap_or_default();
            (format!("{} {}{exit}{ms}", if r.ok { "✓" } else { "✗" }, r.name), r.ok)
        })
        .collect()
}

/// The text a hook popup shows: each run, then its output.
pub(super) fn hook_report(runs: &[HookRun]) -> String {
    let mut out = String::new();
    for (r, (head, _)) in runs.iter().zip(hook_rows(runs)) {
        out.push_str(&head);
        if !r.event.is_empty() {
            out.push_str(&format!("  [{}]", r.event));
        }
        out.push('\n');
        if !r.command.is_empty() {
            out.push_str(&format!("$ {}\n", r.command));
        }
        for (label, text) in [("stdout", &r.stdout), ("stderr", &r.stderr)] {
            if !text.trim().is_empty() {
                out.push_str(&format!("--- {label}\n{}\n", text.trim_end()));
            }
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

/// Tools by how often they were called, most first.
pub(super) fn tool_counts<'a>(tools: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut n: HashMap<&str, usize> = HashMap::new();
    for t in tools {
        *n.entry(t).or_default() += 1;
    }
    let mut v: Vec<(&str, usize)> = n.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    v.into_iter().map(|(t, _)| t.to_string()).collect()
}

/// A column count of `s`, for tests.
#[cfg(test)]
pub(super) fn w(s: &str) -> usize {
    s.width()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_is_read_from_each_harness_raw_line() {
        let claude = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cd x\nls\nwc -l"}}]}}"#;
        assert_eq!(call_command(claude, Some("t1")).as_deref(), Some("cd x\nls\nwc -l"));
        let pi = r#"{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","id":"c9","name":"bash","arguments":{"command":"rg foo"}}]}}"#;
        assert_eq!(call_command(pi, Some("c9")).as_deref(), Some("rg foo"));
        let grok = r#"{"update":{"sessionUpdate":"tool_call","toolCallId":"g1","rawInput":{"command":"make"}}}"#;
        assert_eq!(call_command(grok, None).as_deref(), Some("make"));
        let two = r#"{"content":[{"type":"tool_use","id":"a","input":{"command":"one"}},{"type":"tool_use","id":"b","input":{"command":"two"}}]}"#;
        assert_eq!(call_command(two, Some("b")).as_deref(), Some("two"));
        assert_eq!(call_command("not json", None), None);
        assert_eq!(call_command(r#"{"input":{"command":"  "}}"#, None), None);
    }

    #[test]
    fn an_edit_is_read_for_claude_pi_grok_multiedit_and_write() {
        let claude = r#"{"message":{"content":[{"type":"tool_use","id":"t","name":"Edit","input":{"file_path":"/a.rs","old_string":"x","new_string":"y"}}]}}"#;
        assert_eq!(edit_input(claude, Some("t")), Some(EditInput { path: "/a.rs".into(), edits: vec![("x".into(), "y".into())] }));
        let pi = r#"{"message":{"content":[{"type":"toolCall","id":"p","name":"edit","arguments":{"path":"b.py","oldText":"1","newText":"2"}}]}}"#;
        assert_eq!(edit_input(pi, None).map(|e| (e.path, e.edits)), Some(("b.py".into(), vec![("1".into(), "2".into())])));
        let grok = r#"{"update":{"rawInput":{"path":"c.go","old_str":"a","new_str":"b"}}}"#;
        assert_eq!(edit_input(grok, None).map(|e| e.edits), Some(vec![("a".into(), "b".into())]));
        let multi = r#"{"input":{"file_path":"/m","edits":[{"old_string":"a","new_string":"b"},{"old_string":"c","new_string":"d"}]}}"#;
        assert_eq!(edit_input(multi, None).map(|e| e.edits.len()), Some(2));
        let write = r#"{"input":{"file_path":"/w.txt","content":"hello\nworld"}}"#;
        assert_eq!(edit_input(write, None).map(|e| e.edits), Some(vec![(String::new(), "hello\nworld".into())]));
        assert_eq!(edit_input(r#"{"input":{"command":"ls"}}"#, None), None);
    }

    #[test]
    fn counts_and_lines_come_from_the_diff() {
        let e = EditInput { path: "a.rs".into(), edits: vec![("fn a() {}\n".into(), "fn a() {}\nfn b() {}\nfn c() {}\n".into())] };
        assert_eq!(e.counts(), (2, 0));
        let lines = diff_lines(&e, 60, &Theme::current());
        let text: Vec<String> = lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect()).collect();
        assert!(text.iter().any(|t| t.contains("fn b() {}")), "{text:?}");
        assert!(text.iter().all(|t| w(t) <= 60), "{text:?}");
    }

    #[test]
    fn timings_find_the_slowest_and_sum() {
        assert_eq!(timings([(0, 100), (3, 900), (5, 40)].into_iter()), (Some((3, 900)), 1040));
        assert_eq!(timings(std::iter::empty()), (None, 0));
    }

    #[test]
    fn hooks_badge_and_rows() {
        let ok = HookRun { name: "fmt".into(), ok: true, ms: Some(12), ..Default::default() };
        let bad = HookRun { name: "lint".into(), ok: false, ms: Some(40), exit_code: Some(1), stderr: "boom".into(), ..Default::default() };
        assert_eq!(hook_badge(&[]), None);
        assert_eq!(hook_badge(&[ok.clone()]), Some(("1 hook 12ms".into(), false)));
        assert_eq!(hook_badge(&[ok.clone(), bad.clone()]), Some(("2 hooks 52ms".into(), true)));
        assert_eq!(hook_rows(&[ok.clone(), bad.clone()]), vec![("✓ fmt (12ms)".into(), true), ("✗ lint exit 1 (40ms)".into(), false)]);
        assert!(hook_report(&[ok, bad]).contains("--- stderr\nboom"));
    }

    #[test]
    fn bytes_read_in_m_and_g() {
        assert_eq!(fmt_bytes(412 * 1024 * 1024), "412M");
        assert_eq!(fmt_bytes(1536 * 1024 * 1024), "1.5G");
        assert_eq!(tool_counts(["Bash", "Edit", "Bash"].into_iter()), vec!["Bash", "Edit"]);
    }
}
