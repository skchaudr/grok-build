//! The sessions list drawn the way grok's Dashboard draws its agents: state icon, title, age, a dim line under it,
//! `▾ Group N ───` headers. It reads the ledger the modal already keeps (`shown_roots`, `shown_children`: this
//! machine and the hosts file's machines) and leads with what is running now, its running subagents under it.
//!
//! Views (Tab): Live (running, then by day), Longest (active time), Failed, Projects, Harness.
//! * Active time: the gaps between a session's consecutive events summed, each gap capped at five minutes, so
//!   waiting on the user does not count (`xai_grok_traces::active_sql`, run on each machine's own index).
//! * Failed: the index's `failed`: the session's last event is an error with nothing after it, or its harness
//!   recorded it finishing with an error.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::mpsc;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;
use unicode_width::UnicodeWidthStr;
use xai_grok_traces::live::LiveState;
use xai_grok_traces::{FailKind, SessionRow, Status, fail_kind, source_label};

use super::inspect::{Inspector, Screen};
use super::summaries::Summaries;
use super::views_popup::{ViewPrefs, ViewsPopup};
use super::{TracesModalState, Typing, clean_name, fmt_age, now_ms};
use crate::app::actions::Action;
use crate::app::app_view::InputOutcome;
use crate::input::key::key;
use crate::render::line_utils::truncate_str;
use crate::theme::Theme;
use crate::views::shortcuts_bar::{HintItem, ShortcutsBar};

/// Children shown under an opened parent before `+N more`.
const KIDS: usize = 8;
/// Rows a group shows before `+N more` (Projects, Harness, the older days).
const GROUP: usize = 6;
/// How often active times are queried again.
const ACTIVE_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Live,
    Longest,
    Failed,
    Projects,
    Harness,
}

const VIEWS: [(View, &str); 5] = [
    (View::Live, "Live"),
    (View::Longest, "Longest"),
    (View::Failed, "Failed"),
    (View::Projects, "Projects"),
    (View::Harness, "Harness"),
];

/// What a row is doing, as the table's badge says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowState {
    /// ● its harness is working: a turn, a tool, a compaction, or a permission card.
    Run,
    /// ○ its harness is alive at the prompt: your turn.
    Wait,
    /// ✗ the session itself failed (auth, quota, model, crash).
    Err,
    /// ◇ ended.
    Done,
}

impl RowState {
    fn live(self) -> bool {
        matches!(self, Self::Run | Self::Wait)
    }
}

/// The live fold's answer per session id, local and remote. Until a fold has arrived, and for harnesses with no
/// process to find, a session counts as running when its receipts or file are fresh (`Status::Active`).
#[derive(Clone, Debug, Default)]
pub(super) struct LiveView {
    map: HashMap<String, LiveState>,
    folded: bool,
    /// Other machines whose own live fold has arrived: a row of theirs it left out is not live.
    hosts_folded: HashSet<String>,
}

impl LiveView {
    /// `Some(Run | Wait)` for a session that is live, else `None`.
    pub(super) fn live_state(&self, r: &SessionRow) -> Option<RowState> {
        self.live_state_at(r, now_ms())
    }

    /// Time-parameterized variant so tests and polls can expire fallback `Status::Active` rows past `ACTIVE_WINDOW_MS`.
    pub(super) fn live_state_at(&self, r: &SessionRow, now: i64) -> Option<RowState> {
        match self.map.get(&r.id) {
            Some(LiveState::Prompt) => Some(RowState::Wait),
            Some(LiveState::Ended) => None,
            Some(_) => Some(RowState::Run),
            // The fold looked for this harness's process and found none.
            None if self.folded && r.host.is_none() && r.harness_pid.is_some() => None,
            // That machine's fold looked for it and found no process.
            None if r.harness_pid.is_some() && r.host.as_ref().is_some_and(|h| self.hosts_folded.contains(h)) => None,
            None => {
                // Re-check freshness against `now` so hookless/no-PID rows cannot stay `Run` after `ACTIVE_WINDOW_MS`.
                let fresh = [r.mtime_ms, r.last_event_at, r.updated_at]
                    .into_iter()
                    .flatten()
                    .filter(|&at| at > 0)
                    .max()
                    .is_none_or(|at| now - at < xai_grok_traces::ACTIVE_WINDOW_MS);
                (r.status == Status::Active && fresh).then_some(RowState::Run)
            }
        }
    }
}

/// A helper session that is not worth a row: a title generator's or an empty one.
pub(super) fn is_noise(r: &SessionRow) -> bool {
    let name = clean_name(r);
    let name = name.trim();
    let empty = (name.is_empty() || name.starts_with("(no prompt)")) && r.tool_count == 0;
    is_helper(r) || empty
}

/// A title generator's session (abtop and Claude run one in `$TMPDIR` per title): never a session of yours, even
/// while it runs.
fn is_helper(r: &SessionRow) -> bool {
    matches!(clean_name(r).trim(), "-" | "T") || project(r.cwd.as_deref()) == "T"
}

pub struct Board {
    pub view: View,
    pub(super) prefs: ViewPrefs,
    pub(super) live: LiveView,
    /// The inspector is drawn this frame (set by `render_body`; it needs room).
    inspector_on: bool,
    pub(super) inspector: Inspector,
    pub(super) popup: Option<ViewsPopup>,
    /// Noise rows the list left out, counted at the last `items()`.
    hidden_noise: std::cell::Cell<usize>,
    /// Key of the selected row (session id, or a `+N more` key).
    sel: Option<String>,
    scroll: usize,
    /// Parents whose subagents are all shown (`e`).
    open: HashSet<String>,
    /// Running parents whose running subagents the user folded away (`e`).
    shut: HashSet<String>,
    /// Groups and parents whose `+N more` was opened.
    more: HashSet<String>,
    active: HashMap<String, i64>,
    active_rx: Option<mpsc::Receiver<HashMap<String, i64>>>,
    active_at: Option<Instant>,
    sums: Summaries,
    /// Rows of the follow deck's live strip, filled while that screen is up. `(screen y, session id)`.
    pub(super) strip_hits: Vec<(u16, String)>,
    /// The Also live panel has the keyboard (`L`), and which agent it highlights.
    pub(super) strip_focus: bool,
    pub(super) strip_sel: usize,
}

#[derive(Clone)]
enum It {
    Head(String, usize),
    /// `gap`: a blank line after it (comfortable mode), closing a parent and its subagents.
    Row { row: SessionRow, depth: u8, last: bool, kids: usize, parent: Option<String>, gap: bool },
    More { key: String, hidden: usize, depth: u8, gap: bool },
}

impl It {
    fn key(&self) -> Option<String> {
        match self {
            It::Row { row, .. } => Some(row.id.clone()),
            It::More { key, .. } => Some(key.clone()),
            It::Head(..) => None,
        }
    }
}

/// The repository a session ran in: its folder's name, with worktrees folded into their repository.
pub fn project(cwd: Option<&str>) -> String {
    let Some(c) = cwd.filter(|c| !c.is_empty()) else { return "no folder".into() };
    let c = c.split("/.claude/worktrees/").next().unwrap_or(c);
    let c = c.split("/.worktrees/").next().unwrap_or(c);
    let home = crate::views::dashboard::render::cached_home().unwrap_or("");
    if c == home {
        return "~".into();
    }
    Path::new(c).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| c.to_string())
}

/// `40s`, `14m`, `2h10m`.
pub fn active_label(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        _ => format!("{}h{:02}m", s / 3600, (s / 60) % 60),
    }
}

fn last_at(r: &SessionRow) -> i64 {
    r.last_event_at.or(r.updated_at).unwrap_or(0)
}

/// `Today`, `Yesterday`, `This week`, `Earlier`, in local time.
fn day_bucket(at_ms: i64) -> &'static str {
    use chrono::{Local, TimeZone};
    let Some(at) = Local.timestamp_millis_opt(at_ms).single() else { return "Earlier" };
    let days = (Local::now().date_naive() - at.date_naive()).num_days();
    match days {
        ..=0 => "Today",
        1 => "Yesterday",
        2..=6 => "This week",
        _ => "Earlier",
    }
}

impl Board {
    pub fn new() -> Self {
        Self {
            view: View::Live,
            prefs: ViewPrefs::default(),
            live: LiveView::default(),
            inspector_on: false,
            inspector: Inspector::new(Screen::Timeline),
            popup: None,
            hidden_noise: std::cell::Cell::new(0),
            sel: None,
            scroll: 0,
            open: HashSet::new(),
            shut: HashSet::new(),
            more: HashSet::new(),
            active: HashMap::new(),
            active_rx: None,
            active_at: None,
            sums: Summaries::load(),
            strip_hits: Vec::new(),
            strip_focus: false,
            strip_sel: 0,
        }
    }

    /// Apply saved view choices (`[ui] traces_views`).
    pub(super) fn set_prefs(&mut self, prefs: ViewPrefs) {
        self.prefs = prefs;
        self.inspector.screen = prefs.screen;
    }

    /// Take the live fold's rows. True when the answer changed.
    pub(super) fn set_live(&mut self, rows: impl IntoIterator<Item = (String, LiveState)>, folded: bool) -> bool {
        let hosts_folded = self.live.hosts_folded.clone();
        self.set_live_hosts(rows, folded, hosts_folded)
    }

    /// [`Self::set_live`], with the other machines whose fold has arrived.
    pub(super) fn set_live_hosts(
        &mut self,
        rows: impl IntoIterator<Item = (String, LiveState)>,
        folded: bool,
        hosts_folded: HashSet<String>,
    ) -> bool {
        let next = LiveView { map: rows.into_iter().collect(), folded, hosts_folded };
        let changed = next.folded != self.live.folded || next.map != self.live.map || next.hosts_folded != self.live.hosts_folded;
        self.live = next;
        changed
    }

    pub(super) fn state_of(&self, r: &SessionRow) -> RowState {
        if let Some(s) = self.live.live_state(r) {
            s
        } else if fail_kind(r) == Some(FailKind::Session) {
            RowState::Err
        } else {
            RowState::Done
        }
    }

    fn is_live(&self, r: &SessionRow) -> bool {
        self.live.live_state(r).is_some()
    }

    /// Rows are one line each: asked for, or the inspector needs the height.
    fn tight(&self) -> bool {
        self.prefs.compact || self.inspector_on
    }

    /// The list returns to this session when follow closes.
    pub(super) fn select_id(&mut self, id: String) {
        self.sel = Some(id);
    }

    /// Collect worker results; start the next active-time query and summaries when due. True to redraw.
    pub fn poll(&mut self, state_rows: &[SessionRow], hosts: &[String], db: Option<&Path>) -> bool {
        let mut redraw = false;
        if let Some(rx) = &self.active_rx {
            for m in rx.try_iter() {
                self.active.extend(m);
                redraw = true;
            }
        }
        if self.active_at.is_none_or(|t| t.elapsed() >= ACTIVE_EVERY)
            && let Some(db) = db
        {
            self.active_at = Some(Instant::now());
            self.active_rx = Some(spawn_active(db.to_path_buf(), hosts.to_vec()));
        }
        redraw |= self.sums.poll();
        self.sums.want(state_rows);
        // The spinner on running rows turns once a poll.
        redraw | state_rows.iter().any(|r| self.is_live(r))
    }

    fn active_of(&self, r: &SessionRow) -> Option<i64> {
        self.active.get(&r.id).copied()
    }

    /// Children of `r` the list shows under it, and how many more there are.
    fn kids_of<'a>(&self, r: &SessionRow, kids: &'a HashMap<String, Vec<SessionRow>>) -> (Vec<&'a SessionRow>, usize) {
        let all = kids.get(&r.id).map(Vec::as_slice).unwrap_or(&[]);
        if self.open.contains(&r.id) {
            let mut v: Vec<&SessionRow> = all.iter().collect();
            v.sort_by_key(|k| (!self.is_live(k), -last_at(k)));
            let cap = if self.more.contains(&format!("kids:{}", r.id)) { usize::MAX } else { KIDS };
            let hidden = v.len().saturating_sub(cap);
            v.truncate(cap);
            return (v, hidden);
        }
        if self.shut.contains(&r.id) {
            return (Vec::new(), 0);
        }
        (all.iter().filter(|k| self.is_live(k)).collect(), 0)
    }

    fn push_row(&self, out: &mut Vec<It>, r: &SessionRow, kids: &HashMap<String, Vec<SessionRow>>) {
        let n = kids.get(&r.id).map_or(0, Vec::len);
        let (shown, hidden) = self.kids_of(r, kids);
        out.push(It::Row { row: r.clone(), depth: 0, last: false, kids: n, parent: None, gap: shown.is_empty() });
        let count = shown.len();
        for (i, k) in shown.into_iter().enumerate() {
            let n = kids.get(&k.id).map_or(0, Vec::len);
            let last = i + 1 == count && hidden == 0;
            out.push(It::Row { row: k.clone(), depth: 1, last, kids: n, parent: Some(r.id.clone()), gap: last });
        }
        if hidden > 0 {
            out.push(It::More { key: format!("kids:{}", r.id), hidden, depth: 1, gap: true });
        }
    }

    fn group(&self, out: &mut Vec<It>, label: &str, rows: &[&SessionRow], kids: &HashMap<String, Vec<SessionRow>>, cap: usize) {
        if rows.is_empty() {
            return;
        }
        out.push(It::Head(label.to_string(), rows.len()));
        let key = format!("group:{label}");
        let cap = if self.more.contains(&key) { usize::MAX } else { cap };
        for r in rows.iter().take(cap) {
            self.push_row(out, r, kids);
        }
        if rows.len() > cap {
            out.push(It::More { key, hidden: rows.len() - cap, depth: 0, gap: true });
        }
    }

    /// Roots that count as live: running or waiting themselves, or with a live subagent.
    fn live_root(&self, r: &SessionRow, kids: &HashMap<String, Vec<SessionRow>>) -> bool {
        self.is_live(r) || kids.get(&r.id).is_some_and(|k| k.iter().any(|k| self.is_live(k)))
    }

    /// Roots with the noise left out unless asked for. Live ones always stay.
    fn visible_roots<'a>(&self, roots: &'a [SessionRow], kids: &HashMap<String, Vec<SessionRow>>) -> Vec<&'a SessionRow> {
        let mut hidden = 0;
        let out = roots
            .iter()
            .filter(|r| {
                let keep = self.prefs.noise || (!is_helper(r) && (self.live_root(r, kids) || !is_noise(r)));
                hidden += usize::from(!keep);
                keep
            })
            .collect();
        self.hidden_noise.set(hidden);
        out
    }

    fn items(&self, roots: &[SessionRow], kids: &HashMap<String, Vec<SessionRow>>) -> Vec<It> {
        let mut out = Vec::new();
        let live = |r: &SessionRow| self.live_root(r, kids);
        let mut by_recent: Vec<&SessionRow> = self.visible_roots(roots, kids);
        by_recent.sort_by_key(|r| -last_at(r));
        match self.view {
            View::Live => {
                let mut now: Vec<&SessionRow> = by_recent.iter().copied().filter(|r| live(r)).collect();
                // Working first, then the ones waiting on you.
                now.sort_by_key(|r| (self.state_of(r) != RowState::Run, -last_at(r)));
                self.group(&mut out, "Live", &now, kids, usize::MAX);
                for day in ["Today", "Yesterday", "This week", "Earlier"] {
                    let rows: Vec<&SessionRow> = by_recent.iter().copied().filter(|r| !live(r) && day_bucket(last_at(r)) == day).collect();
                    let cap = if day == "Today" { usize::MAX } else { GROUP * 2 };
                    self.group(&mut out, day, &rows, kids, cap);
                }
            }
            View::Longest => {
                let mut rows = by_recent.clone();
                rows.sort_by_key(|r| -self.active_of(r).unwrap_or(-1));
                self.group(&mut out, "Most active time", &rows, kids, 30);
            }
            View::Failed => {
                let mut rows: Vec<&SessionRow> =
                    roots.iter().chain(kids.values().flatten()).filter(|r| fail_kind(r).is_some()).collect();
                rows.sort_by_key(|r| -last_at(r));
                rows.dedup_by(|a, b| a.id == b.id);
                // The session failing is not the same as its last tool call erroring.
                for (label, kind) in [("Session failed", FailKind::Session), ("Last call errored", FailKind::LastCall)] {
                    let group: Vec<&SessionRow> = rows.iter().copied().filter(|r| fail_kind(r) == Some(kind)).collect();
                    if group.is_empty() {
                        continue;
                    }
                    out.push(It::Head(label.into(), group.len()));
                    let key = format!("group:{label}");
                    let cap = if self.more.contains(&key) { usize::MAX } else { 40 };
                    for r in group.iter().take(cap) {
                        let parent = r.parent_id.clone();
                        out.push(It::Row { row: (*r).clone(), depth: 0, last: false, kids: kids.get(&r.id).map_or(0, Vec::len), parent, gap: true });
                    }
                    if group.len() > cap {
                        out.push(It::More { key, hidden: group.len() - cap, depth: 0, gap: true });
                    }
                }
            }
            View::Projects | View::Harness => {
                let name = |r: &SessionRow| {
                    if self.view == View::Projects { project(r.cwd.as_deref()) } else { source_label(&r.source).to_string() }
                };
                let mut order: Vec<String> = Vec::new();
                let mut groups: HashMap<String, Vec<&SessionRow>> = HashMap::new();
                for r in &by_recent {
                    let n = name(r);
                    if !groups.contains_key(&n) {
                        order.push(n.clone());
                    }
                    groups.entry(n).or_default().push(r);
                }
                for n in order {
                    self.group(&mut out, &n, &groups[&n], kids, GROUP);
                }
            }
        }
        out
    }

    /// Lines each item takes, its spacing included.
    fn height(&self, it: &It) -> usize {
        let gap = |g: bool| usize::from(g && !self.tight());
        match it {
            It::Head(..) => 2,
            It::Row { gap: g, .. } => 1 + usize::from(!self.prefs.compact) + gap(*g),
            It::More { gap: g, .. } => 1 + gap(*g),
        }
    }

    /// The session rows the board lists now, in the order they are drawn: what ←/→ walks in the deck.
    pub(super) fn listed(&self, roots: &[SessionRow], kids: &HashMap<String, Vec<SessionRow>>) -> Vec<SessionRow> {
        self.items(roots, kids)
            .into_iter()
            .filter_map(|i| match i {
                It::Row { row, .. } => Some(row),
                _ => None,
            })
            .collect()
    }

    fn selectable(items: &[It]) -> Vec<usize> {
        items.iter().enumerate().filter(|(_, it)| !matches!(it, It::Head(..))).map(|(i, _)| i).collect()
    }

    fn sel_pos(&self, items: &[It], sel: &[usize]) -> usize {
        self.sel
            .as_ref()
            .and_then(|k| sel.iter().position(|&i| items[i].key().as_ref() == Some(k)))
            .unwrap_or(0)
    }

    fn move_by(&mut self, items: &[It], delta: isize) {
        let sel = Self::selectable(items);
        if sel.is_empty() {
            return;
        }
        let pos = self.sel_pos(items, &sel) as isize + delta;
        let pos = pos.clamp(0, sel.len() as isize - 1) as usize;
        self.sel = items[sel[pos]].key();
    }

    fn selected<'a>(&self, items: &'a [It]) -> Option<&'a It> {
        let sel = Self::selectable(items);
        sel.get(self.sel_pos(items, &sel)).map(|&i| &items[i])
    }
}

/// Active times from this machine's index and each host's, keyed as the ledger keys rows.
fn spawn_active(db: std::path::PathBuf, hosts: Vec<String>) -> mpsc::Receiver<HashMap<String, i64>> {
    let (tx, rx) = mpsc::channel();
    let since = now_ms() - 30 * 86_400_000;
    let local_tx = tx.clone();
    std::thread::spawn(move || {
        if let Ok(index) = xai_grok_traces::TraceIndex::open(&db)
            && let Ok(m) = index.active_ms(since)
        {
            let _ = local_tx.send(m);
        }
    });
    for target in hosts {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let sql = xai_grok_traces::active_sql(since);
            let out = std::process::Command::new("ssh")
                .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=3"])
                .arg(&target)
                .arg(format!("sqlite3 \"$HOME/.grok/traces/traces.sqlite\" '{sql}'"))
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output();
            let Ok(out) = out else { return };
            let label = xai_grok_traces::remote::label(&target);
            let m = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| {
                    let (id, ms) = l.rsplit_once('|')?;
                    Some((format!("{label}:{id}"), ms.trim().parse().ok()?))
                })
                .collect();
            let _ = tx.send(m);
        });
    }
    rx
}

pub fn handle_key(state: &mut TracesModalState, key: &KeyEvent) -> InputOutcome {
    match key.code {
        KeyCode::Char('/') => {
            state.typing = Typing::Ledger;
            return InputOutcome::Changed;
        }
        KeyCode::Char('?') => {
            state.help = true;
            return InputOutcome::Changed;
        }
        KeyCode::Esc if !state.query.is_empty() => {
            state.query.clear();
            state.deep = false;
            state.refresh();
            return InputOutcome::Changed;
        }
        _ => {}
    }
    if let Some(b) = state.board.as_mut()
        && let Some(mut popup) = b.popup.take()
    {
        let (out, close) = popup.key(key, &mut b.prefs);
        b.inspector.screen = b.prefs.screen;
        if !close {
            b.popup = Some(popup);
        }
        return out;
    }
    let items = state.board.as_mut().expect("board").items(&state.shown_roots, &state.shown_children);
    let selected = match state.board.as_ref().expect("board").selected(&items) {
        Some(It::Row { row, .. }) => Some(row.clone()),
        _ => None,
    };
    if let Some(out) = state.control_key(selected, key) {
        return out;
    }
    let b = state.board.as_mut().expect("board");
    match key.code {
        KeyCode::Down | KeyCode::Char('j') => b.move_by(&items, 1),
        KeyCode::Up | KeyCode::Char('k') => b.move_by(&items, -1),
        KeyCode::PageDown => b.move_by(&items, 10),
        KeyCode::PageUp => b.move_by(&items, -10),
        KeyCode::Char('g') | KeyCode::Home => b.move_by(&items, isize::MIN / 2),
        KeyCode::Char('G') | KeyCode::End => b.move_by(&items, isize::MAX / 2),
        KeyCode::Tab | KeyCode::BackTab => {
            let i = VIEWS.iter().position(|(v, _)| *v == b.view).unwrap_or(0);
            let back = key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT);
            let n = VIEWS.len();
            b.view = VIEWS[if back { (i + n - 1) % n } else { (i + 1) % n }].0;
            b.scroll = 0;
        }
        KeyCode::Char(c @ '1'..='5') => {
            b.view = VIEWS[c as usize - '1' as usize].0;
            b.scroll = 0;
        }
        KeyCode::Char('c') => b.prefs.compact = !b.prefs.compact,
        KeyCode::Char('n') => b.prefs.noise = !b.prefs.noise,
        KeyCode::Char('i') => b.prefs.inspector = !b.prefs.inspector,
        KeyCode::Char(c @ ('t' | 'm' | 'a')) => {
            // Each swaps the lower pane's screen, and shows the pane if it was hidden.
            b.inspector.screen = match c {
                't' => Screen::Timeline,
                'm' => Screen::Chat,
                _ => Screen::Files,
            };
            b.prefs.screen = b.inspector.screen;
            b.prefs.inspector = true;
        }
        KeyCode::Char('[') => b.inspector.scroll_by(3),
        KeyCode::Char(']') => b.inspector.scroll_by(-3),
        KeyCode::Char('V') => b.popup = Some(ViewsPopup::new(b.prefs)),
        KeyCode::Char('f') => match b.selected(&items).cloned() {
            Some(It::Row { row, .. }) => return follow_row(state, row),
            _ => return InputOutcome::Unchanged,
        },
        KeyCode::Char('e') => match b.selected(&items) {
            Some(It::Row { row, kids, .. }) if *kids > 0 => {
                // Shows every subagent; again folds them all away; again shows them all.
                let id = row.id.clone();
                if b.open.remove(&id) {
                    b.shut.insert(id);
                } else {
                    b.shut.remove(&id);
                    b.open.insert(id);
                }
            }
            Some(It::Row { parent: Some(p), .. }) => {
                // `e` on a subagent folds its parent back, leaving the parent selected.
                let p = p.clone();
                b.open.remove(&p);
                b.shut.insert(p.clone());
                b.sel = Some(p);
            }
            Some(It::More { key, .. }) => {
                b.more.insert(key.clone());
            }
            _ => return InputOutcome::Unchanged,
        },
        KeyCode::Enter => match b.selected(&items).cloned() {
            Some(It::Row { row, .. }) => return open(state, row),
            Some(It::More { key, .. }) => {
                b.more.insert(key);
            }
            _ => return InputOutcome::Unchanged,
        },
        KeyCode::Char('r') => {
            let row = match b.selected(&items) {
                Some(It::Row { row, .. }) => Some(row.clone()),
                _ => None,
            };
            return state.resume(row);
        }
        KeyCode::Char('y') => {
            let Some(It::Row { row, .. }) = b.selected(&items) else { return InputOutcome::Unchanged };
            let text = session_text(row, b.state_of(row), &state.local_host);
            state.copy_note = Some(format!("{}'s details", clean_name(row)));
            return InputOutcome::Action(Action::TracesCopy { text });
        }
        KeyCode::Char('R') => {
            state.scanning = true;
            return InputOutcome::Action(Action::TracesRescan);
        }
        _ => return InputOutcome::Unchanged,
    }
    InputOutcome::Changed
}

/// A running session on this machine, for the follow deck when grok's view cannot read its harness.
pub(super) fn enter_follows(row: &SessionRow) -> bool {
    row.host.is_none() && row.status == Status::Active
}

/// `f`: the follow deck for any session, live or ended; `open` (Enter's route) only when there is no index to read.
fn follow_row(state: &mut TracesModalState, row: SessionRow) -> InputOutcome {
    if state.open_follow_row(row.clone()) {
        InputOutcome::Changed
    } else {
        open(state, row)
    }
}

/// grok's own session view, for the harnesses it can read.
pub(super) fn grok_action(row: SessionRow) -> Option<Action> {
    match row.source.as_str() {
        "grok" => Some(Action::TracesOpenGrok(Box::new(row))),
        "claude" | "pi" | "dpi" | "codex" => Some(Action::TracesOpenClaude(Box::new(row))),
        _ => None,
    }
}

/// Enter: grok's view, live or ended, for the harnesses it reads; it tails a running session and carries the
/// "Also live" strip. A running local session of another harness gets the follow deck; anything else its events.
pub(super) fn open(state: &mut TracesModalState, row: SessionRow) -> InputOutcome {
    if let Some(action) = grok_action(row.clone()) {
        return InputOutcome::Action(action);
    }
    if enter_follows(&row) && state.open_follow_row(row.clone()) {
        return InputOutcome::Changed;
    }
    state.open_session(row);
    InputOutcome::Changed
}

pub fn handle_mouse(state: &mut TracesModalState, mouse: &MouseEvent) -> InputOutcome {
    let delta = match mouse.kind {
        MouseEventKind::ScrollDown => 3,
        MouseEventKind::ScrollUp => -3,
        _ => return InputOutcome::Unchanged,
    };
    let items = state.board.as_mut().expect("board").items(&state.shown_roots, &state.shown_children);
    state.board.as_mut().expect("board").move_by(&items, delta);
    InputOutcome::Changed
}

pub fn render(buf: &mut Buffer, area: Rect, state: &mut TracesModalState) {
    render_body(buf, area, state);
    if state.help {
        super::help::render_help(buf, area, "Traces keys", &super::help::board_hints(), &Theme::current());
    } else if let Some(b) = state.board.as_ref()
        && let Some(p) = &b.popup
    {
        p.render(buf, area, &b.prefs, &Theme::current());
    }
}

fn render_body(buf: &mut Buffer, area: Rect, state: &mut TracesModalState) {
    let theme = Theme::current();
    let base = Style::default().bg(theme.bg_base);
    // The agent view under the list (its composer) is already painted: wipe it.
    ratatui::widgets::Clear.render(area, buf);
    buf.set_style(area, base);
    if area.width < 30 || area.height < 6 {
        return;
    }
    let now = now_ms();
    // Content sits two columns in, as the Dashboard's does.
    let x = area.x + 2;
    let w = area.width.saturating_sub(4);
    // The row under the tabs holds the search while one is typed or kept.
    if state.typing == Typing::Ledger || !state.query.is_empty() {
        let (text, style) = if state.typing == Typing::Ledger {
            (format!("/{}▏", state.query), Style::default().fg(theme.text_primary).bg(theme.bg_base))
        } else {
            let deep = if state.deep { "  (events too)" } else { "" };
            (format!("/{}{deep}   Esc clears", state.query), Style::default().fg(theme.fuzzy_accent).bg(theme.bg_base))
        };
        buf.set_line(x, area.y + 1, &Line::from(Span::styled(truncate_str(&text, w as usize), style)), w);
    }
    let footer_y = area.y + area.height - 1;
    let status = state.status_line().or_else(|| state.scanning.then(|| "indexing…".to_string()));
    let status_h = u16::from(status.is_some());
    let full = Rect::new(x, area.y + 2, w, area.height.saturating_sub(3 + status_h));
    // Table over inspector: the inspector needs room to be worth it.
    let want_inspector = state.board.as_ref().is_some_and(|b| b.prefs.inspector) && full.height >= 20;
    let (list, lower) = if want_inspector {
        let top = (full.height * 45 / 100).max(8);
        (Rect { height: top, ..full }, Some(Rect::new(full.x, full.y + top, full.width, full.height - top)))
    } else {
        (full, None)
    };
    state.board.as_mut().expect("board").inspector_on = lower.is_some();
    let items = state.board.as_mut().expect("board").items(&state.shown_roots, &state.shown_children);
    render_header(buf, Rect::new(x, area.y, w, 1), state, &theme);
    if let Some(msg) = status {
        if state.confirming() {
            buf.set_line(x, footer_y - 1, &super::control::warning_line(&msg, w as usize, &theme), w);
        } else {
            let style = if state.steering() { Style::default().fg(theme.text_primary) } else { theme.dim() };
            buf.set_line(x, footer_y - 1, &Line::from(Span::styled(truncate_str(&msg, w as usize), style.bg(theme.bg_base))), w);
        }
    }
    render_footer(buf, Rect::new(area.x, footer_y, area.width, 1));

    let badges: HashMap<String, &'static str> = items
        .iter()
        .filter_map(|it| match it {
            It::Row { row, .. } => state.owner_badge(row).map(|b| (row.id.clone(), b)),
            _ => None,
        })
        .collect();
    let selected_row = state
        .board
        .as_ref()
        .and_then(|b| match b.selected(&items) {
            Some(It::Row { row, .. }) => Some(row.clone()),
            _ => None,
        });
    let db = state.index.as_ref().map(|i| i.db_path().to_path_buf());
    let (row_cells, cols) = {
        let b = state.board.as_ref().expect("board");
        let row_cells: Vec<Option<Cells>> = items
            .iter()
            .map(|it| match it {
                It::Row { row, depth, .. } => Some(cells(b, row, *depth, badges.get(&row.id).copied(), &state.local_host, now)),
                _ => None,
            })
            .collect();
        let cols = {
            let all: Vec<&Cells> = row_cells.iter().flatten().collect();
            Cols::fit(b.view, &all, w as usize)
        };
        (row_cells, cols)
    };
    // A row on another machine is read over ssh to it.
    let target = selected_row.as_ref().filter(|r| r.host.is_some()).and_then(|r| state.target_for(r));
    let b = state.board.as_mut().expect("board");
    if let Some(lower) = lower {
        match &selected_row {
            Some(row) => {
                let running = b.is_live(row);
                let db = if row.host.is_none() { db.as_deref() } else { None };
                b.inspector.follow(&row.id, running, target, db);
                b.inspector.render(buf, lower, &theme);
            }
            None => b.inspector.render_empty(buf, lower, &theme),
        }
    }
    if items.is_empty() {
        let msg = match b.view {
            View::Failed => "No failed sessions.",
            View::Live if b.hidden_noise.get() > 0 => "Nothing live. n shows the helper sessions left out.",
            _ if state.scanning => "Indexing sessions…",
            _ => "No sessions yet.",
        };
        buf.set_line(x, list.y, &Line::from(Span::styled(msg, theme.dim().bg(theme.bg_base))), w);
        return;
    }
    // The column header, then the rows under it.
    buf.set_line(x, list.y, &header_line(&cols, b.view, w as usize, &theme), w);
    let list = Rect { y: list.y + 1, height: list.height.saturating_sub(1), ..list };
    let sel = Board::selectable(&items);
    let pos = b.sel_pos(&items, &sel);
    let sel_idx = sel.get(pos).copied().unwrap_or(0);
    b.sel = items[sel_idx].key();
    // Scroll so the selected item and the header above it stay in view.
    let tops: Vec<usize> = items.iter().scan(0, |acc, it| {
        let t = *acc;
        *acc += b.height(it);
        Some(t)
    }).collect();
    let h = list.height as usize;
    let sel_top = tops[sel_idx];
    let sel_bot = sel_top + b.height(&items[sel_idx]);
    if sel_top < b.scroll {
        b.scroll = if sel_idx > 0 && matches!(items[sel_idx - 1], It::Head(..)) { tops[sel_idx - 1] } else { sel_top };
    } else if sel_bot > b.scroll + h {
        b.scroll = sel_bot.saturating_sub(h);
    }
    for (i, it) in items.iter().enumerate() {
        let top = tops[i];
        let ht = b.height(it);
        if top + ht <= b.scroll || top >= b.scroll + h {
            continue;
        }
        let y0 = list.y as isize + top as isize - b.scroll as isize;
        let selected = i == sel_idx;
        match it {
            It::Head(label, n) => {
                // Comfortable rows end in a blank line already; compact ones get it above the header instead.
                let y = y0 + isize::from(b.tight() && i > 0);
                if y >= list.y as isize && y < (list.y + list.height) as isize {
                    head(buf, x, y as u16, w, label, *n, &theme);
                }
            }
            It::Row { row, depth, last, kids, parent, .. } => {
                let parent_name = state_parent_name(&state.shown_roots, parent.as_deref(), b.view);
                let Some(c) = &row_cells[i] else { continue };
                let lines = row_lines(b, row, c, &cols, *depth, *last, *kids, parent_name, w, &theme);
                let bg = if selected { theme.bg_visual } else { theme.bg_base };
                for (dy, line) in lines.into_iter().enumerate() {
                    let y = y0 + dy as isize;
                    if y < list.y as isize || y >= (list.y + list.height) as isize {
                        continue;
                    }
                    let y = y as u16;
                    buf.set_style(Rect::new(x, y, w, 1), Style::default().bg(bg));
                    let mark = if selected && dy == 0 { "▶" } else { " " };
                    buf.set_string(x, y, mark, Style::default().fg(theme.path).bg(bg).add_modifier(Modifier::BOLD));
                    buf.set_line(x + 1, y, &line, w.saturating_sub(1));
                    for cx in x..x + w {
                        if let Some(cell) = buf.cell_mut((cx, y)) {
                            cell.set_bg(bg);
                        }
                    }
                }
            }
            It::More { hidden, depth, .. } => {
                if y0 >= list.y as isize {
                    let bg = if selected { theme.bg_visual } else { theme.bg_base };
                    let y = y0 as u16;
                    buf.set_style(Rect::new(x, y, w, 1), Style::default().bg(bg));
                    let mark = if selected { "▶" } else { " " };
                    buf.set_string(x, y, mark, Style::default().fg(theme.path).bg(bg).add_modifier(Modifier::BOLD));
                    let indent = if *depth > 0 { "    └ " } else { "  " };
                    let text = format!("{indent}{hidden} more");
                    buf.set_string(x + 1, y, text, theme.dim().bg(bg));
                }
            }
        }
    }
}

/// The parent's name, shown beside a failed subagent in the Failed view.
fn state_parent_name(roots: &[SessionRow], parent: Option<&str>, view: View) -> Option<String> {
    if view != View::Failed {
        return None;
    }
    let p = parent?;
    roots.iter().find(|r| r.id == p).map(clean_name)
}

fn head(buf: &mut Buffer, x: u16, y: u16, w: u16, label: &str, n: usize, theme: &Theme) {
    let bg = theme.bg_base;
    let lead = format!("{} {label}", crate::glyphs::disclosure_open());
    let count = format!(" {n} ");
    let used = lead.width() + count.width();
    let rule = "─".repeat((w as usize).saturating_sub(used));
    let line = Line::from(vec![
        Span::styled(lead, theme.muted().bg(bg).add_modifier(Modifier::BOLD)),
        Span::styled(count, theme.dim().bg(bg)),
        Span::styled(rule, Style::default().fg(theme.selection_border).bg(bg)),
    ]);
    buf.set_line(x, y, &line, w);
}

/// The badge: glyph, its word, its color. Static, so a poll does not redraw the glyph.
fn badge(state: RowState, theme: &Theme) -> (&'static str, &'static str, ratatui::style::Color) {
    match state {
        RowState::Run => ("●", "Run", theme.accent_running),
        RowState::Wait => ("○", "Wait", theme.warning),
        RowState::Err => ("✗", "Failed", theme.accent_error),
        RowState::Done => ("◇", "Done", theme.gray),
    }
}

/// `Running Bash: cargo build`, from the index's last meaningful event.
fn doing(row: &SessionRow, state: RowState) -> Option<String> {
    let now = row.now.as_deref()?.trim();
    // A bare tool name says nothing (`Tool` is Claude's `tools-used` record, indexed before it was bookkeeping).
    let bare = !now.is_empty() && now.len() <= 24 && now.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if now.is_empty() || bare {
        return None;
    }
    Some(match state {
        RowState::Done if fail_kind(row) == Some(FailKind::LastCall) => format!("last call ✗ · {now}"),
        _ => now.to_string(),
    })
}

/// The list's columns after the title, fitted to the rows it holds: `(label, width)`, a width of 0 left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cols {
    pub(super) harness: usize,
    pub(super) model: usize,
    pub(super) project: usize,
    pub(super) machine: usize,
    pub(super) age: usize,
}

/// Columns are this far apart.
const GAP: usize = 2;
/// The state column: `✗ Failed`.
const STATE_W: usize = 8;
/// The title never gets less than this while a column could give way.
const TITLE_MIN: usize = 28;

/// What a row shows in each column after its title.
pub(super) struct Cells {
    harness: String,
    model: String,
    model_history: Option<String>,
    project: String,
    machine: String,
    age: String,
}

/// `y` on the board: the session as text, one `Field: value` per line. A session on another machine carries its
/// machine before its path.
pub(super) fn session_text(row: &SessionRow, state: RowState, local: &str) -> String {
    let state = match state {
        RowState::Run => "Run",
        RowState::Wait => "Wait",
        RowState::Err => "Failed",
        RowState::Done => "Done",
    };
    let machine = row.host.as_deref().unwrap_or(local);
    let path = row.file_path.display();
    let path = if machine.is_empty() { path.to_string() } else { format!("{machine}:{path}") };
    [
        ("Title", clean_name(row)),
        ("Harness", source_label(&row.source).to_string()),
        ("Model", row.model_label().unwrap_or_default()),
        ("Project", row.cwd.clone().unwrap_or_default()),
        ("Id", super::own_id(row)),
        ("State", state.to_string()),
        ("Path", path),
    ]
    .into_iter()
    .filter(|(_, v)| !v.is_empty())
    .map(|(k, v)| format!("{k}: {v}"))
    .collect::<Vec<_>>()
    .join("\n")
}

fn cells(b: &Board, row: &SessionRow, depth: u8, owner: Option<&str>, local: &str, now: i64) -> Cells {
    let harness = if depth > 0 {
        row.agent_type.clone().filter(|t| !t.is_empty() && t != "general-purpose").unwrap_or_else(|| "subagent".into())
    } else {
        let mut h = source_label(&row.source).to_string();
        h.extend(owner.map(|o| format!(" {o}")));
        h
    };
    let model = row
        .model
        .as_deref()
        .map(|m| super::render::short_model(m.rsplit('/').next().unwrap_or(m)).to_string())
        .unwrap_or_default();
    let model_history = row.previous_model.as_ref().and_then(|_| row.model_label());
    let project = if depth > 0 || b.view == View::Projects {
        String::new()
    } else {
        project(row.cwd.as_deref())
    };
    let machine = row.host.clone().unwrap_or_else(|| local.to_string());
    let age = if b.view == View::Longest {
        b.active_of(row).map(active_label).unwrap_or_default()
    } else {
        fmt_age(now - last_at(row))
    };
    Cells {
        harness,
        model,
        model_history,
        project,
        machine,
        age,
    }
}

impl Cols {
    fn labels(view: View) -> [&'static str; 5] {
        ["Harness", "Model", "Project", "Machine", if view == View::Longest { "Active" } else { "Age" }]
    }

    /// Widths that fit every row's cell (each capped), with columns dropped while the title would get less than
    /// [`TITLE_MIN`]: the harness first, then the model, the machine, the project. The age always stays.
    fn fit(view: View, all: &[&Cells], w: usize) -> Self {
        let labels = Self::labels(view);
        let widest = |f: fn(&Cells) -> &str, label: &str, cap: usize| {
            all.iter().map(|c| f(c).width()).max().unwrap_or(0).max(label.width()).min(cap)
        };
        let mut c = Cols {
            harness: widest(|c| &c.harness, labels[0], 18),
            model: widest(|c| &c.model, labels[1], 16),
            project: if view == View::Projects { 0 } else { widest(|c| &c.project, labels[2], 22) },
            machine: widest(|c| &c.machine, labels[3], 14),
            age: widest(|c| &c.age, labels[4], 7),
        };
        if all.iter().all(|c| c.model.is_empty()) {
            c.model = 0;
        }
        for drop in [0, 1, 3, 2] {
            if c.title_room(w) >= TITLE_MIN {
                break;
            }
            match drop {
                0 => c.harness = 0,
                1 => c.model = 0,
                3 => c.machine = 0,
                _ => c.project = 0,
            }
        }
        if c.model > 0 {
            let spare = c.title_room(w).saturating_sub(TITLE_MIN);
            let max = c.model + spare;
            c.model = all
                .iter()
                .filter_map(|cell| cell.model_history.as_deref())
                .map(UnicodeWidthStr::width)
                .filter(|width| *width <= max)
                .max()
                .unwrap_or(c.model)
                .max(c.model);
        }
        c
    }

    fn widths(&self) -> [usize; 5] {
        [self.harness, self.model, self.project, self.machine, self.age]
    }

    /// Columns the right side takes, its gaps included.
    fn right(&self) -> usize {
        self.widths().iter().filter(|&&w| w > 0).map(|w| w + GAP).sum()
    }

    /// Room left for the title on a line `w` wide (after the one-column marker).
    fn title_room(&self, w: usize) -> usize {
        w.saturating_sub(1 + STATE_W + GAP + self.right())
    }

    /// The right side's text: each cell padded to its column, the age right-aligned.
    fn right_text(&self, cells: [&str; 5]) -> String {
        let mut out = String::new();
        for (i, (w, cell)) in self.widths().into_iter().zip(cells).enumerate() {
            if w == 0 {
                continue;
            }
            let (t, _) = split_at_width(cell, w);
            out.push_str(&" ".repeat(GAP));
            if i == 4 {
                out.push_str(&format!("{t:>w$}"));
            } else {
                out.push_str(&format!("{t:<w$}"));
            }
        }
        out
    }
}

/// The header over the list: `State  Title  …  Harness  Model  Project  Machine  Age`.
fn header_line(cols: &Cols, view: View, w: usize, theme: &Theme) -> Line<'static> {
    let style = Style::default().fg(theme.text_secondary).add_modifier(Modifier::BOLD);
    let room = cols.title_room(w);
    let left = format!(" {:<STATE_W$}{}{:<room$}", "State", " ".repeat(GAP), "Title");
    Line::from(vec![Span::styled(left, style), Span::styled(cols.right_text(Cols::labels(view)), style)])
}

/// A row: its state, its title and the columns on one line; under it (unless compact) a dim `└ ` line with what
/// it last said or is doing, and its subagent count.
#[allow(clippy::too_many_arguments)]
fn row_lines(
    b: &Board,
    row: &SessionRow,
    cells: &Cells,
    cols: &Cols,
    depth: u8,
    last: bool,
    kids: usize,
    parent_name: Option<String>,
    w: u16,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let w = w as usize;
    let state = b.state_of(row);
    let (glyph, word, color) = badge(state, theme);
    let dim = theme.dim();
    let room = cols.title_room(w);
    let tree = if depth > 0 { if last { "└ " } else { "├ " } } else { "" };
    let (title, _) = split_at_width(&clean_name(row), room.saturating_sub(tree.width()));
    let title_style = Style::default().fg(theme.text_primary).add_modifier(if depth == 0 { Modifier::BOLD } else { Modifier::empty() });
    let pad = room.saturating_sub(tree.width() + title.width());
    let model = cells
        .model_history
        .as_deref()
        .filter(|m| m.width() <= cols.model)
        .unwrap_or(&cells.model);
    let right = cols.right_text([
        &cells.harness,
        model,
        &cells.project,
        &cells.machine,
        &cells.age,
    ]);
    let first = Line::from(vec![
        Span::styled(format!("{glyph} "), Style::default().fg(color)),
        Span::styled(format!("{word:<w$}", w = STATE_W - 2), Style::default().fg(color)),
        Span::raw(" ".repeat(GAP)),
        Span::styled(tree.to_string(), dim),
        Span::styled(title, title_style),
        Span::raw(" ".repeat(pad)),
        Span::styled(right, theme.muted()),
    ]);
    if b.prefs.compact {
        return vec![first];
    }
    let mut said = String::new();
    if let Some(p) = parent_name {
        said.push_str(&format!("in {p} · "));
    }
    let summary = if state.live() { doing(row, state).or_else(|| b.sums.get(row)) } else { b.sums.get(row).or_else(|| doing(row, state)) };
    match summary {
        Some(s) => said.push_str(&s),
        None => said.push_str(&format!("{} calls · {} events", row.tool_count, row.event_count)),
    }
    let badge = if kids > 0 {
        let open = b.open.contains(&row.id);
        format!("{kids} subagent{}{}", if kids == 1 { "" } else { "s" }, if open { "" } else { " (e)" })
    } else {
        String::new()
    };
    // Drawn one column in, after the selection marker.
    let w = w.saturating_sub(1);
    let indent = STATE_W + GAP + tree.width();
    let room = w.saturating_sub(indent + 2 + badge.width() + GAP);
    let (s, _) = split_at_width(&said, room);
    let used = indent + 2 + s.width();
    vec![
        first,
        Line::from(vec![
            Span::raw(" ".repeat(indent)),
            Span::styled("└ ", Style::default().fg(theme.gray_dim)),
            Span::styled(s, theme.muted()),
            Span::raw(" ".repeat(w.saturating_sub(used + badge.width()))),
            Span::styled(badge, Style::default().fg(theme.accent_user)),
        ]),
    ]
}

/// The first `w` columns of `s` on one line (`…` when cut), and whether it was cut.
pub(super) fn split_at_width(s: &str, w: usize) -> (String, bool) {
    let s = s.replace(['\n', '\r', '\t'], " ");
    if s.width() <= w {
        return (s, false);
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in s.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw + 1 > w {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out = out.trim_end().to_string();
    out.push('…');
    (out, true)
}

fn render_header(buf: &mut Buffer, area: Rect, state: &TracesModalState, theme: &Theme) {
    let bg = theme.bg_base;
    let b = state.board.as_ref().expect("board");
    let mut spans = vec![Span::styled("traces ", Style::default().fg(theme.text_primary).bg(bg).add_modifier(Modifier::BOLD))];
    for (v, name) in VIEWS {
        let style = if v == b.view {
            Style::default().fg(theme.accent_user).bg(bg).add_modifier(Modifier::BOLD)
        } else {
            theme.dim().bg(bg)
        };
        spans.push(Span::styled(format!(" {name} "), style));
    }
    let left = Line::from(spans);
    let all: Vec<&SessionRow> = state.shown_roots.iter().chain(state.shown_children.values().flatten()).collect();
    // The same predicate as the Live section's head: roots that are live or have a live subagent.
    let live_roots: Vec<&SessionRow> = state.shown_roots.iter().filter(|r| b.live_root(r, &state.shown_children)).collect();
    let run = live_roots.iter().filter(|r| b.state_of(r) != RowState::Wait).count();
    let wait = live_roots.len() - run;
    let subs = state.shown_children.values().flatten().filter(|k| b.is_live(k)).count();
    let today = state.shown_roots.iter().filter(|r| day_bucket(last_at(r)) == "Today").count();
    let failed = all.iter().filter(|r| fail_kind(r) == Some(FailKind::Session) && day_bucket(last_at(r)) == "Today").count();
    let mut chips: Vec<Span> = Vec::new();
    let mut chip = |glyph: &'static str, color, n: usize, label: &str| {
        if !chips.is_empty() {
            chips.push(Span::styled("  ", Style::default().bg(bg)));
        }
        chips.push(Span::styled(format!("{glyph} "), Style::default().fg(color).bg(bg)));
        chips.push(Span::styled(format!("{n} {label}"), theme.dim().bg(bg)));
    };
    chip("●", theme.accent_running, run, "running");
    if wait > 0 {
        chip("○", theme.warning, wait, "waiting");
    }
    if subs > 0 {
        chip("└", theme.gray_dim, subs, if subs == 1 { "subagent" } else { "subagents" });
    }
    chip(crate::glyphs::diamond_hollow(), theme.gray_dim, today, "today");
    if failed > 0 {
        chip("✗", theme.accent_error, failed, "failed today");
    }
    let hidden = b.hidden_noise.get();
    if hidden > 0 {
        chip("·", theme.gray_dim, hidden, "hidden (n)");
    }
    let right = Line::from(chips);
    buf.set_line(area.x, area.y, &left, area.width);
    let rw = right.width() as u16;
    if left.width() as u16 + rw + 2 <= area.width {
        buf.set_line(area.x + area.width - rw, area.y, &right, rw);
    }
}

fn render_footer(buf: &mut Buffer, area: Rect) {
    let hints = super::help::board_footer();
    let inner = Rect { x: area.x + 2, width: area.width.saturating_sub(2), ..area };
    ShortcutsBar::new(&hints).render(inner, buf);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, cwd: &str, active: bool, failed: bool, at: i64) -> SessionRow {
        SessionRow {
            id: id.into(),
            source: "claude".into(),
            title: format!("title {id}"),
            cwd: Some(cwd.into()),
            status: if active { Status::Active } else { Status::Completed },
            failed,
            last_event_at: Some(at),
            ..Default::default()
        }
    }

    #[test]
    fn project_folds_worktrees_into_their_repository() {
        assert_eq!(project(Some("/r/grok-build/.claude/worktrees/traces-proto-c")), "grok-build");
        assert_eq!(project(Some("/r/trace-deck")), "trace-deck");
        assert_eq!(project(None), "no folder");
    }

    #[test]
    fn live_view_leads_with_running_and_its_running_subagents() {
        let now = now_ms();
        let roots = vec![row("a", "/r/x", false, false, now - 1000), row("b", "/r/y", true, false, now - 5000)];
        let mut kids = HashMap::new();
        let mut done = row("b1", "/r/y", false, false, now - 9000);
        done.parent_id = Some("b".into());
        let mut live = row("b2", "/r/y", true, false, now);
        live.parent_id = Some("b".into());
        kids.insert("b".to_string(), vec![done, live]);
        let mut board = Board::new();
        let keys: Vec<String> = board.items(&roots, &kids).iter().map(|i| match i {
            It::Head(l, _) => format!("#{l}"),
            other => other.key().unwrap_or_default(),
        }).collect();
        assert_eq!(keys, ["#Live", "b", "b2", "#Today", "a"], "only the running subagent shows under its running parent");
        board.open.insert("b".into());
        let keys: Vec<String> = board.items(&roots, &kids).iter().filter_map(It::key).collect();
        assert_eq!(keys, ["b", "b2", "b1", "a"], "e shows every subagent, running first");
    }

    #[test]
    fn failed_view_lists_failed_subagents_too() {
        let now = now_ms();
        let roots = vec![row("a", "/r/x", false, true, now), row("b", "/r/x", false, false, now)];
        let mut k = row("b1", "/r/x", false, true, now - 10);
        k.parent_id = Some("b".into());
        let kids = HashMap::from([("b".to_string(), vec![k])]);
        let mut board = Board::new();
        board.view = View::Failed;
        let keys: Vec<String> = board.items(&roots, &kids).iter().filter_map(It::key).collect();
        assert_eq!(keys, ["a", "b1"]);
    }

    #[test]
    fn enter_follows_a_running_local_session() {
        let live = row("a", "/r/x", true, false, 0);
        let ended = row("b", "/r/x", false, false, 0);
        let mut remote = row("c", "/r/x", true, false, 0);
        remote.host = Some("sab-air".into());
        assert!(enter_follows(&live));
        assert!(!enter_follows(&ended));
        assert!(!enter_follows(&remote));
    }

    fn keys_of(board: &Board, roots: &[SessionRow], kids: &HashMap<String, Vec<SessionRow>>) -> Vec<String> {
        board
            .items(roots, kids)
            .iter()
            .map(|i| match i {
                It::Head(l, _) => format!("#{l}"),
                other => other.key().unwrap_or_default(),
            })
            .collect()
    }

    #[test]
    fn a_session_at_its_prompt_stays_live_as_wait() {
        let now = now_ms();
        // Its receipts are old (Completed), but the fold found its process alive at the prompt.
        let mut a = row("a", "/r/x", false, false, now - 3_600_000);
        a.harness_pid = Some(42);
        let mut b = row("b", "/r/y", true, false, now);
        b.harness_pid = Some(43);
        let mut board = Board::new();
        board.set_live([("a".into(), LiveState::Prompt), ("b".into(), LiveState::Working)], true);
        assert_eq!(board.state_of(&a), RowState::Wait);
        assert_eq!(board.state_of(&b), RowState::Run);
        let roots = vec![a, b];
        assert_eq!(keys_of(&board, &roots, &HashMap::new()), ["#Live", "b", "a"], "working first, then your turn");
    }

    #[test]
    fn a_dead_process_is_done_once_the_fold_has_looked() {
        let now = now_ms();
        let mut a = row("a", "/r/x", true, false, now);
        a.harness_pid = Some(42);
        let mut board = Board::new();
        assert_eq!(board.state_of(&a), RowState::Run, "before a fold, fresh receipts count");
        board.set_live([], true);
        assert_eq!(board.state_of(&a), RowState::Done);
        // A harness with no process to find keeps the receipt-age rule.
        let b = row("b", "/r/x", true, false, now);
        assert_eq!(board.state_of(&b), RowState::Run);
    }

    #[test]
    fn noise_rows_hide_until_asked_for_and_are_counted() {
        let now = now_ms();
        let mut title_gen = row("g", "/r/x", false, false, now);
        title_gen.title = "-".into();
        let mut empty = row("e", "/r/x", false, false, now);
        empty.title = "(no prompt) · x".into();
        let real = row("r", "/r/x", false, false, now);
        let roots = vec![title_gen, empty, real];
        let mut board = Board::new();
        assert_eq!(keys_of(&board, &roots, &HashMap::new()), ["#Today", "r"]);
        assert_eq!(board.hidden_noise.get(), 2);
        board.prefs.noise = true;
        assert_eq!(keys_of(&board, &roots, &HashMap::new()).len(), 4);
    }

    #[test]
    fn the_header_count_matches_the_live_section_with_a_running_subagent() {
        let now = now_ms();
        let roots = vec![row("p", "/r/x", true, false, now)];
        let mut k = row("k", "/r/x", true, false, now);
        k.parent_id = Some("p".into());
        let kids = HashMap::from([("p".to_string(), vec![k])]);
        let mut state = TracesModalState::open(None);
        state.set_shown_for_test(roots, kids);
        let mut buf = Buffer::empty(Rect::new(0, 0, 120, 1));
        render_header(&mut buf, Rect::new(0, 0, 120, 1), &state, &Theme::current());
        let text: String = (0..120).map(|x| buf[(x, 0)].symbol().to_string()).collect();
        assert!(text.contains("1 running") && text.contains("1 subagent"), "{text}");
        assert!(!text.contains("2 running"), "the subagent is counted apart, not as a second running session: {text}");
    }

    #[test]
    fn failed_view_splits_session_failures_from_a_last_call_that_errored() {
        let now = now_ms();
        let mut session = row("s", "/r/x", false, true, now);
        session.now = Some("You've hit your Fable limit".into());
        let mut call = row("c", "/r/x", false, true, now - 10);
        call.now = Some("Bash: cargo build".into());
        let roots = vec![call, session];
        let mut board = Board::new();
        board.view = View::Failed;
        assert_eq!(keys_of(&board, &roots, &HashMap::new()), ["#Session failed", "s", "#Last call errored", "c"]);
        assert_eq!(board.state_of(&roots[1]), RowState::Err);
        assert_eq!(board.state_of(&roots[0]), RowState::Done, "a tool error alone is not a failed session");
    }

    #[test]
    fn stale_active_fallback_expires_past_active_window() {
        let lv = LiveView { map: HashMap::new(), folded: true, ..Default::default() };
        let now = 1_000_000;
        let fresh = row("fresh", "/r/x", true, false, now - 60_000);
        assert_eq!(lv.live_state_at(&fresh, now), Some(RowState::Run));
        let stale = row("stale", "/r/x", true, false, now - xai_grok_traces::ACTIVE_WINDOW_MS - 1);
        assert_eq!(lv.live_state_at(&stale, now), None, "hookless Active row must expire past ACTIVE_WINDOW_MS");
    }

    fn screen(state: &mut TracesModalState, w: u16, h: u16) -> Vec<String> {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        render_body(&mut buf, area, state);
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>().trim_end().to_string()).collect()
    }

    fn sample_rows(now: i64) -> Vec<SessionRow> {
        let mut a = row("a", "/r/grok-build", false, false, now - 120_000);
        a.title = "Traces home polish".into();
        a.model = Some("claude-sonnet-5-5".into());
        a.now = Some("Here is where y stands".into());
        let mut b = row("b", "/Users/x/repos/agentos-dashboard", false, false, now - 3_600_000);
        b.source = "pi".into();
        b.host = Some("sab-air".into());
        b.model = Some("gpt-6.2-astra".into());
        b.title = "Review this handoff for any unsupported completion claim".into();
        b.label = Some("2026-12-09T10-12-23-840Z_01a25a4a-3a9f-7099-b7f1-bdeed8719914".into());
        vec![a, b]
    }

    #[test]
    fn rows_have_column_headers_and_uncut_columns() {
        let now = now_ms();
        for w in [160u16, 100] {
            let mut state = TracesModalState::open(None);
            state.set_shown_for_test(sample_rows(now), HashMap::new());
            state.board.as_mut().unwrap().prefs.inspector = false;
            let lines = screen(&mut state, w, 20);
            println!("--- {w} cols\n{}", lines.join("\n"));
            let head = lines.iter().find(|l| l.contains("State") && l.contains("Title")).expect("header");
            for col in ["Project", "Machine", "Age"] {
                assert!(head.contains(col), "{w}: {head}");
            }
            let pi = lines.iter().find(|l| l.contains("Review this")).expect("pi row");
            assert!(pi.contains("agentos-dashboard") && pi.contains("sab-air") && pi.contains(" 1h"), "{w}: {pi}");
            assert!(!pi.contains("2026-12-09T"), "the file name is no title: {pi}");
            assert!(!pi.contains("sab-air:"), "{pi}");
            let a = lines.iter().position(|l| l.contains("Traces home polish")).expect("row a");
            assert!(lines[a + 1].contains("└ Here is where y stands"), "the preview sits under the row: {}", lines[a + 1]);
            assert!(!lines[a].contains("Here is where"), "the title stands alone: {}", lines[a]);
            if w == 160 {
                assert!(head.contains("Model") && lines[a].contains("sonnet-5-5"), "{}", lines[a]);
            }
        }
    }

    #[test]
    fn a_model_switch_shows_both_models_when_the_column_has_room() {
        let mut rows = sample_rows(now_ms());
        let switched = &mut rows[1];
        switched.model = Some("gpt-6.2-sol".into());
        switched.previous_model = Some("gemini-4-argon".into());
        let label = "gpt-6.2-sol (was gemini-4-argon)";
        assert!(session_text(switched, RowState::Done, "local").contains(label));
        let mut state = TracesModalState::open(None);
        state.set_shown_for_test(rows, HashMap::new());
        state.board.as_mut().unwrap().prefs.inspector = false;
        assert!(
            screen(&mut state, 160, 20)
                .iter()
                .any(|line| line.contains(label))
        );
    }

    #[test]
    fn a_remote_row_takes_its_machines_fold() {
        let now = now_ms();
        let mut waiting = row("sab-air:claude:w", "/r/delta", false, false, now - 3_000_000);
        waiting.host = Some("sab-air".into());
        waiting.harness_pid = Some(7);
        let mut helper = row("sab-air:claude:h", "/private/var/folders/5p/x/T", true, false, now - 2_000);
        helper.host = Some("sab-air".into());
        helper.harness_pid = Some(8);
        helper.title = "-".into();
        helper.now = Some("Approve Four-Step Scout Plan".into());
        let mut board = Board::new();
        assert_eq!(board.state_of(&helper), RowState::Run, "before sab-air's fold, a fresh file counts");
        board.set_live_hosts([("sab-air:claude:w".to_string(), LiveState::Prompt)], true, HashSet::from(["sab-air".to_string()]));
        assert_eq!(board.state_of(&waiting), RowState::Wait);
        assert_eq!(board.state_of(&helper), RowState::Done, "sab-air's fold found no process for it");
        let roots = vec![waiting, helper];
        assert_eq!(keys_of(&board, &roots, &HashMap::new()), ["#Live", "sab-air:claude:w"], "the title generator is not listed");
    }
}
