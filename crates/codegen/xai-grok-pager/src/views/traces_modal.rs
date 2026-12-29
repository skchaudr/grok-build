//! `/traces`: ledger of local agent sessions → trajectory → raw-line inspector.
//!
//! Queries run synchronously against the local index (cheap); discovery and
//! parsing run in a background effect and refresh the ledger when done.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
use xai_grok_traces::live::{self, LiveRow, LiveState};
use xai_grok_traces::remote::{self, EventQuery, Fetched, RemoteFilter};
use xai_grok_traces::{EventFilter, EventRow, RECEIPT_WINDOW_MS, SOURCES, SessionFilter, SessionRow, Sort, Status, TraceIndex, source_label};

use crate::app::actions::Action;
use crate::app::app_view::InputOutcome;
use crate::render::line_utils::truncate_str;
use crate::theme::Theme;
use crate::views::modal_window::{self, ModalContentArea, ModalSizing, ModalWindowConfig, ModalWindowState, Shortcut};
use crate::views::traces_body;
use crate::views::traces_follow::Follow;
use crate::views::traces_fold::{FoldNode, FoldState, FoldTree};
use crate::views::traces_outline::{self, OutlineItem, OutlineKey, PROMPT_LEAD};
use crate::views::traces_payload::{self, Payload, Shape};

pub(super) use super::traces_body::{pretty, INPUT_KEYS, TEXT_KEYS};

mod board;
mod cass_search;
mod control;
mod deck;
mod help;
mod inspect;
mod standalone;
pub(crate) mod stats;
mod summaries;
mod views_popup;
mod keys;
mod live_list;
mod render;

pub(crate) use self::control::warning_line;
pub(crate) use self::help::{hub_view_hints, render_help, trace_view_hints};
pub use self::keys::*;
pub use self::live_list::*;
pub use self::render::*;

pub const TITLE: &str = "Traces";
const PAGE: usize = 500;
/// Rows one scroll-wheel notch moves the selection.
const WHEEL: isize = 3;
const EVENT_PAGE: usize = 5000;
/// Children shown under a parent before `+N more`.
const MAX_KIDS: usize = 6;
/// Most wrapped lines a message body shows before its `… Enter for inspector` tail.
const BODY_LINES: usize = 200;
/// Columns before a trajectory row's text: `#line` and the role chip, each with a space.
const TEXT_COL: usize = 14;
/// Columns before a turn's header text, and before its continuation rows: the fold mark.
const MARK_W: usize = 2;
/// Shortest prompt header kept beside a turn's counts suffix; less than this and the counts go.
const MIN_HEAD_W: usize = 8;
/// Deepest ledger level: roots are 0, and nothing below depth `MAX_DEPTH` is loaded or shown.
const MAX_DEPTH: usize = 8;
/// Tree-guide levels drawn in the ledger (the node's own level included); deeper ones are cut to `…`.
const GUIDE_LEVELS: usize = 3;
const PEEK_TAIL: usize = 20;
/// Separators between a folded call's body and its result.
pub(super) const RESULT_SEP: &str = "── result ──";
pub(super) const RESULT_ERR_SEP: &str = "── ✗ result ──";
/// Key prefix of a `+N more` node; it cannot collide with a session id.
const MORE_KEY: &str = "\u{1}more:";
/// How often remote hosts are refetched while the modal is open.
const REMOTE_EVERY: Duration = Duration::from_secs(10);
/// A status line stays up this long, then the next poll or key clears it.
const STATUS_TTL: Duration = Duration::from_secs(4);
/// Remote body fetches allowed in flight at once; the rest wait for a later render.
const MAX_BODY_FETCHES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    List,
    Trajectory,
    Inspector,
    /// `grok live` / `L`: the running agents, one row each.
    Live,
    /// `f` / Enter on a live row: one session's tail, ticked in process by a `Follower`.
    Follow,
}

/// Which line editor has the keyboard, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Typing {
    No,
    Ledger,
    Events,
    Live,
    /// The cass search prompt (`S`).
    Cass,
}

/// A parent trajectory parked while its dispatch child is open: the session, the selected row and the outline folds.
struct Trail {
    session: SessionRow,
    sel: Option<OutlineKey>,
    folds: FoldState<OutlineKey>,
    seen: HashSet<OutlineKey>,
}

/// The event filters (search text, errors only, tool); a change re-opens the matching turns and runs.
type FilterSig = (String, bool, Option<usize>);

pub struct TracesModalState {
    pub window: ModalWindowState,
    pub mode: Mode,
    index: Option<TraceIndex>,
    pub scanning: bool,
    pub status: Option<String>,
    /// When `status` was set. Cleared with it; the line expires after [`STATUS_TTL`].
    status_at: Option<Instant>,
    /// The resume command `r` just sent to `TracesCopy`; names the copy in the status line.
    copy_note: Option<String>,
    /// The Rex session this pager runs in (`$REX_SESSION`): `r` opens a harness's own resume in a tab of it.
    rex: Option<String>,
    /// Jump, stop and steer (`control.rs`).
    ctl: control::Control,
    /// `?`: the current screen's keys are shown; any key closes them.
    pub(crate) help: bool,
    /// Index health problem (over cap, ...); shown red under the tabs.
    pub health: Option<String>,
    /// Hook receipts arrived within `RECEIPT_WINDOW_MS`.
    pub live: bool,
    /// Highest receipt id seen; a change means the index moved under us.
    watermark: i64,
    /// When the ledger was last refreshed, so hookless/no-PID sessions still expire and update on a timer.
    last_refresh: Instant,
    typing: Typing,

    pub source_tab: usize,
    pub query: String,
    deep: bool,
    pub errors_only: bool,
    pub active_only: bool,
    pub sort: Sort,
    /// `a`: every session, flat (children and trivial ones included).
    pub show_all: bool,
    /// Root sessions as queried.
    pub sessions: Vec<SessionRow>,
    children: HashMap<String, Vec<SessionRow>>,
    /// Parents whose `+N more` overflow is expanded.
    kids_all: HashSet<String>,
    /// Collapsed ledger nodes, keyed by session id (or `+N more` key).
    folds: FoldState<String>,
    /// Parents that already got their default fold (collapsed below the roots).
    fold_seen: HashSet<String>,
    /// Every ledger node in preorder, folded or not.
    tree: FoldTree<String>,
    /// Parallel to `tree.nodes`.
    nodes: Vec<Node>,
    /// The visible ledger: indices into `nodes`. `selected` indexes this.
    ledger: Vec<usize>,
    pub selected: usize,
    scroll: usize,

    pub session: Option<SessionRow>,
    pub events: Vec<EventRow>,
    event_scroll: usize,
    /// The selected row's key and screen line (from the list top) as last painted.
    anchor: Option<(OutlineKey, usize)>,
    pub event_errors_only: bool,
    pub event_query: String,
    /// `n`: show system/bookkeeping rows too, dimmed.
    pub include_noise: bool,
    /// Per event: the tool result folded into that call row.
    folded: Vec<Option<Fold>>,
    /// Per event: a result shown inside its call row, so it gets no outline row of its own.
    hidden: Vec<bool>,
    /// The trajectory outline over `events`; `oshown` lists the visible rows (indices into `outline`).
    outline: FoldTree<OutlineKey>,
    outline_items: Vec<OutlineItem>,
    /// Collapsed outline rows.
    ofolds: FoldState<OutlineKey>,
    /// Foldable outline rows that already got their default fold.
    oseen: HashSet<OutlineKey>,
    oshown: Vec<usize>,
    /// Screen lines of each `oshown` row from the last trajectory render. `0` draws nothing and
    /// cannot be selected. Cleared when the outline changes, until the next render measures it.
    row_h: Vec<usize>,
    /// List or trajectory viewport from the last render, in screen cells. `None` until then.
    hit_list: Option<HitList>,
    /// The selected row, by key: kept across folds, filters and live growth.
    sel: Option<OutlineKey>,
    /// `f`: after a poll appends events, select the last visible row.
    follow: bool,
    /// Text width the outline was last built for; 0 until the first render, so no prompt rows yet.
    outline_w: usize,
    /// An opener's body arrived, so its prompt may have changed: rebuild before measuring.
    dirty_outline: bool,
    /// Event line of every opener turn. A stored `Ev` key for one of these means its turn row.
    opener_lines: HashSet<i64>,
    /// Full text per event line (pretty JSON of its raw line), loaded when its row shows.
    bodies: HashMap<i64, String>,
    body_pending: HashSet<i64>,
    /// Lines whose last read failed; not cached, so `l` retries them.
    body_failed: HashSet<i64>,
    body_tx: mpsc::Sender<BodyMsg>,
    body_rx: mpsc::Receiver<BodyMsg>,
    /// Children of the open session (dispatch targets), oldest first.
    session_children: Vec<SessionRow>,
    /// Per event: which of `session_children` its dispatch started.
    dispatch_child: Vec<Option<usize>>,
    /// Bumped by every synchronous query; a worker snapshot from an older one is dropped.
    generation: u64,
    inflight: Option<mpsc::Receiver<Snapshot>>,

    /// ssh targets from `~/.grok/traces/hosts`.
    hosts: Vec<String>,
    /// 0 = all, 1 = this machine, 2.. = `hosts[n - 2]`.
    pub host_filter: usize,
    /// Last rows per host (tagged: `host` set, `host:`-prefixed ids).
    remote_rows: HashMap<String, Vec<SessionRow>>,
    /// Per host: why the last fetch failed.
    remote_err: HashMap<String, String>,
    remote_rx: Option<mpsc::Receiver<HostResult>>,
    remote_pending: usize,
    remote_at: Option<Instant>,
    /// Events of the open remote session, unfiltered, as fetched with `remote_noise`.
    remote_all: Vec<EventRow>,
    remote_noise: bool,
    remote_loading: bool,
    remote_ev: Option<mpsc::Receiver<RemoteEvents>>,
    raw_rx: Option<mpsc::Receiver<(String, Result<String, String>)>>,
    /// Raw line of the inspected remote event, for `y`.
    raw_source: Option<String>,
    /// Synthetic raw lines (event line → source) when the index has none.
    raw_lines: HashMap<i64, String>,
    /// Tool-call line whose peek overlay is open.
    peek: Option<i64>,
    /// What the ledger shows: roots after filters and merge, with their children.
    shown_roots: Vec<SessionRow>,
    shown_children: HashMap<String, Vec<SessionRow>>,
    parent_name: Option<String>,
    /// Sessions we descended from with Enter on a dispatch row.
    trail: Vec<Trail>,
    /// Outline row to reveal once the restored trajectory has its events (remote loads are async).
    reveal: Option<OutlineKey>,
    /// Filters as the outline last saw them.
    filter_seen: FilterSig,
    tools: Vec<String>,
    pub tool_filter: Option<usize>,

    pub raw: Option<String>,
    raw_scroll: usize,
    /// What Enter shows: the payload (command and result, or text); `m` flips to `raw`.
    payload: Payload,

    /// The follow screen's state; `Some` in `Mode::Follow` and in the payload opened from it.
    follow_view: Option<Follow>,
    /// The payload view was opened from the follow screen: Esc goes back there, not to a trajectory.
    follow_return: bool,
    /// Opened over a workflow transcript solely to show one session's follow deck.
    pub(crate) deck_only: bool,

    /// Live screen: local rows as last folded, and the titles of parents the fold did not return.
    live_rows: Vec<LiveRow>,
    live_titles: HashMap<String, String>,
    remote_live: HashMap<String, RemoteLive>,
    live_collapsed: HashSet<String>,
    live_sel: Option<String>,
    live_sel_idx: usize,
    live_scroll: usize,
    live_query: String,
    standalone: bool,
    live_return: bool,
    live_exit: bool,
    live_gen: u64,
    live_worker: Option<FoldWorker>,
    live_inflight: bool,
    /// When the local rows were folded: their ages advance by the time since.
    live_fold_at: Instant,
    /// Empty-state receipt counts, from the fold worker; the total is asked for only until nonzero.
    live_folded: bool,
    live_receipts_hour: i64,
    live_receipts_any: bool,
    live_rx: Option<mpsc::Receiver<LiveHostResult>>,
    live_pending: usize,
    live_at: Option<Instant>,
    local_host: String,
    /// The sessions list drawn in `Mode::List` in place of the ledger. `open` sets it; the ledger's own tests leave it off.
    board: Option<board::Board>,
    /// `S`: the cass search screen, drawn in `Mode::List` in place of the board or ledger while it is `Some`.
    cass: Option<cass_search::View>,
    /// Bumped by every search and by leaving the screen; an answer carrying an older one is dropped.
    cass_gen: u64,
    cass_tx: mpsc::Sender<cass_search::Msg>,
    cass_rx: mpsc::Receiver<cass_search::Msg>,
}

#[derive(Clone, Debug)]
enum Item {
    Row { row: SessionRow },
    More { parent: String, hidden: usize },
}

/// One ledger node, parallel to `FoldTree::nodes`.
#[derive(Clone, Debug)]
struct Node {
    item: Item,
    /// Per level 1..=depth: whether that level's node is the last of its siblings.
    guides: Vec<bool>,
    /// Rows under this node, `+N more` overflow included.
    hidden: usize,
}

/// Preorder flattening of the ledger: a session, then its shown children, then its `+N more`.
struct Flatten<'a> {
    kids: &'a HashMap<String, Vec<SessionRow>>,
    all_kids: &'a HashSet<String>,
    tree: Vec<FoldNode<String>>,
    nodes: Vec<Node>,
    /// Cycle and repeat guard.
    seen: HashSet<String>,
}

impl Flatten<'_> {
    fn session(&mut self, row: &SessionRow, parent: Option<usize>, guides: Vec<bool>) {
        if !self.seen.insert(row.id.clone()) {
            return;
        }
        let me = self.push(Item::Row { row: row.clone() }, row.id.clone(), parent, &guides);
        if guides.len() >= MAX_DEPTH {
            return;
        }
        let kids_map: &HashMap<String, Vec<SessionRow>> = self.kids;
        let Some(kids) = kids_map.get(&row.id) else { return };
        let shown = if kids.len() > MAX_KIDS && !self.all_kids.contains(&row.id) { MAX_KIDS } else { kids.len() };
        let more = shown < kids.len();
        // Children that `session` will skip (already seen, or repeated in this list) get no guide, so the last one drawn is `└─`.
        let mut ids = HashSet::new();
        let live: Vec<&SessionRow> =
            kids.iter().take(shown).filter(|c| !self.seen.contains(&c.id) && ids.insert(c.id.as_str())).collect();
        for (i, c) in live.iter().enumerate() {
            let mut g = guides.clone();
            g.push(!more && i + 1 == live.len());
            self.session(c, Some(me), g);
        }
        if more {
            let mut g = guides;
            g.push(true);
            let item = Item::More { parent: row.id.clone(), hidden: kids.len() - shown };
            self.push(item, format!("{MORE_KEY}{}", row.id), Some(me), &g);
        }
    }

    fn push(&mut self, item: Item, key: String, parent: Option<usize>, guides: &[bool]) -> usize {
        self.tree.push(FoldNode { key, parent, depth: guides.len() });
        self.nodes.push(Node { item, guides: guides.to_vec(), hidden: 0 });
        self.tree.len() - 1
    }

    /// Fills `Node::hidden` bottom-up: each node counts its descendants.
    fn finish(mut self) -> (FoldTree<String>, Vec<Node>) {
        for j in (0..self.tree.len()).rev() {
            let Some(p) = self.tree.get(j).and_then(|n| n.parent) else { continue };
            let weight = match self.nodes.get(j).map(|n| &n.item) {
                Some(Item::More { hidden, .. }) => *hidden,
                _ => 1,
            };
            let add = self.nodes.get(j).map_or(0, |n| n.hidden) + weight;
            if let Some(parent) = self.nodes.get_mut(p) {
                parent.hidden += add;
            }
        }
        (FoldTree { nodes: self.tree }, self.nodes)
    }
}

/// Tree guides for a node: `│` past ancestors that have later siblings, `├─`/`└─` for its own level.
/// Only the last `GUIDE_LEVELS` levels are drawn; anything deeper is cut to a leading `…`.
fn guide_prefix(guides: &[bool]) -> String {
    let Some((&last, ancestors)) = guides.split_last() else { return String::new() };
    let keep = ancestors.len().saturating_sub(GUIDE_LEVELS - 1);
    let (mut s, ancestors) = match ancestors.get(keep..) {
        Some(tail) if keep > 0 => ("… ".to_string(), tail),
        _ => (String::new(), ancestors),
    };
    for &a in ancestors {
        s.push_str(if a { "   " } else { "│  " });
    }
    s.push_str(if last { "└─ " } else { "├─ " });
    s
}

/// A tool result folded into the call row before it.
#[derive(Clone, Debug, PartialEq)]
struct Fold {
    error: bool,
    detail: Option<String>,
}

/// An event row's text parts: a call's tool title (with its two spaces), the header text, and the suffix
/// (child session, folded result). `body_w` is the text cell, `suffix_w` the suffix cell (0 when none).
#[derive(Default)]
struct EventHead {
    title: String,
    head: String,
    suffix: String,
    suffix_w: usize,
    body_w: usize,
    failed: bool,
    chip: bool,
    age: bool,
    tokens: bool,
}

/// What `r` resumes: the harness and its own session id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeTarget {
    pub source: String,
    pub native_id: String,
}

pub fn resume_target(row: &SessionRow) -> Option<ResumeTarget> {
    let stem = row.file_path.file_stem()?.to_str()?;
    let native_id = match row.source.as_str() {
        "claude" => stem.to_string(),
        // rollout-<timestamp>-<uuid>.jsonl
        "codex" => stem.get(stem.len().checked_sub(36)?..)?.to_string(),
        "grok" => row.file_path.parent()?.file_name()?.to_str()?.to_string(),
        _ => return None,
    };
    Some(ResumeTarget { source: row.source.clone(), native_id })
}

/// What `r` does for a row: resume in this pager, or copy the harness's own resume command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResumeAction {
    InPager(ResumeTarget),
    CopyCommand(String),
}

pub fn resume_action(row: &SessionRow) -> Option<ResumeAction> {
    if let Some(t) = resume_target(row) {
        return Some(ResumeAction::InPager(t));
    }
    resume_command(row).map(ResumeAction::CopyCommand)
}

/// The harness's own resume command for a row, to paste into a shell (`y`).
pub fn resume_command(row: &SessionRow) -> Option<String> {
    let q = |s: &str| shlex::try_quote(s).map(|c| c.into_owned()).ok();
    let cd = match &row.cwd {
        Some(cwd) => format!("cd {} && ", q(cwd)?),
        None => String::new(),
    };
    if let Some(t) = resume_target(row) {
        let id = q(&t.native_id)?;
        return Some(match t.source.as_str() {
            "claude" => format!("{cd}claude --resume {id}"),
            "codex" => format!("{cd}codex resume {id}"),
            _ => format!("{cd}grok --resume {id}"),
        });
    }
    let path = q(row.file_path.to_str()?)?;
    let cmd = match row.source.as_str() {
        "pi" => format!("{cd}pi --session {path}"),
        "omp" => format!("{cd}omp --resume {path}"),
        // chat id = transcript stem
        "cursor" => format!("cursor-agent --resume {}", q(row.file_path.file_stem()?.to_str()?)?),
        _ => return None,
    };
    Some(cmd)
}

/// How `r` resumes a row: in grok, by running this (a new Rex tab), or by copying this (no Rex to open a tab in).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Resume {
    Grok(ResumeTarget),
    Tab(Vec<String>),
    Copy(String),
}

/// The harness's own id for `row`: what its resume takes, else its recorded native id, else the index id without
/// a machine prefix.
pub(super) fn own_id(row: &SessionRow) -> String {
    if let Some(t) = resume_target(row) {
        return t.native_id;
    }
    if let Some(n) = row.native_id.clone().filter(|n| !n.is_empty()) {
        return n;
    }
    match &row.host {
        Some(h) => row.id.strip_prefix(&format!("{h}:")).unwrap_or(&row.id).to_string(),
        None => row.id.clone(),
    }
}

fn tab_source(tab: usize) -> Option<&'static str> {
    tab.checked_sub(1).and_then(|i| SOURCES.get(i).copied())
}

impl TracesModalState {
    pub fn open(index: Option<TraceIndex>) -> Self {
        let mut s = Self::open_with_hosts(index, remote::hosts());
        s.board = Some(board::Board::new());
        s
    }

    pub fn open_with_hosts(index: Option<TraceIndex>, hosts: Vec<String>) -> Self {
        let (body_tx, body_rx) = mpsc::channel();
        let (cass_tx, cass_rx) = mpsc::channel();
        let mut s = Self {
            window: ModalWindowState::new(),
            mode: Mode::List,
            status: index.is_none().then(|| "trace index unavailable".to_string()),
            status_at: index.is_none().then(Instant::now),
            copy_note: None,
            rex: if cfg!(test) { None } else { std::env::var("REX_SESSION").ok().filter(|s| !s.is_empty()) },
            ctl: control::Control::default(),
            help: false,
            index,
            health: None,
            live: false,
            watermark: 0,
            last_refresh: Instant::now(),
            scanning: true,
            typing: Typing::No,
            source_tab: 0,
            query: String::new(),
            deep: false,
            errors_only: false,
            active_only: false,
            sort: Sort::Updated,
            show_all: false,
            sessions: Vec::new(),
            children: HashMap::new(),
            kids_all: HashSet::new(),
            folds: FoldState::new(),
            fold_seen: HashSet::new(),
            tree: FoldTree { nodes: Vec::new() },
            nodes: Vec::new(),
            ledger: Vec::new(),
            selected: 0,
            scroll: 0,
            session: None,
            events: Vec::new(),
            event_scroll: 0,
            anchor: None,
            event_errors_only: false,
            event_query: String::new(),
            include_noise: false,
            folded: Vec::new(),
            hidden: Vec::new(),
            outline: FoldTree { nodes: Vec::new() },
            outline_items: Vec::new(),
            ofolds: FoldState::new(),
            oseen: HashSet::new(),
            oshown: Vec::new(),
            row_h: Vec::new(),
            hit_list: None,
            sel: None,
            follow: false,
            outline_w: 0,
            dirty_outline: false,
            opener_lines: HashSet::new(),
            bodies: HashMap::new(),
            body_pending: HashSet::new(),
            body_failed: HashSet::new(),
            body_tx,
            body_rx,
            session_children: Vec::new(),
            dispatch_child: Vec::new(),
            generation: 0,
            inflight: None,
            hosts,
            host_filter: 0,
            remote_rows: HashMap::new(),
            remote_err: HashMap::new(),
            remote_rx: None,
            remote_pending: 0,
            remote_at: None,
            remote_all: Vec::new(),
            remote_noise: false,
            remote_loading: false,
            remote_ev: None,
            raw_rx: None,
            raw_source: None,
            raw_lines: HashMap::new(),
            peek: None,
            shown_roots: Vec::new(),
            shown_children: HashMap::new(),
            parent_name: None,
            trail: Vec::new(),
            reveal: None,
            filter_seen: FilterSig::default(),
            tools: Vec::new(),
            tool_filter: None,
            raw: None,
            raw_scroll: 0,
            payload: Payload::default(),
            follow_view: None,
            follow_return: false,
            deck_only: false,
            live_rows: Vec::new(),
            live_titles: HashMap::new(),
            remote_live: HashMap::new(),
            live_collapsed: HashSet::new(),
            live_sel: None,
            live_sel_idx: 0,
            live_scroll: 0,
            live_query: String::new(),
            standalone: false,
            live_return: false,
            live_exit: false,
            live_gen: 0,
            live_worker: None,
            live_inflight: false,
            live_fold_at: Instant::now(),
            live_folded: false,
            live_receipts_hour: 0,
            live_receipts_any: false,
            live_rx: None,
            live_pending: 0,
            live_at: None,
            local_host: short_hostname(),
            board: None,
            cass: None,
            cass_gen: 0,
            cass_tx,
            cass_rx,
        };
        s.watermark = s.index.as_ref().and_then(|i| i.receipts_watermark().ok()).unwrap_or(0);
        s.refresh();
        s.poll_live();
        s
    }

    /// Live mode, driven by the app's 1s poll while the modal is open. Returns whether to redraw.
    pub fn poll_live(&mut self) -> bool {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        self.poll_live_at(now)
    }

    pub(crate) fn set_status(&mut self, msg: impl Into<String>) {
        self.status = Some(msg.into());
        self.status_at = Some(Instant::now());
    }

    fn clear_status(&mut self) {
        self.status = None;
        self.status_at = None;
    }

    /// Clear a status line that has been up for [`STATUS_TTL`]. True when it cleared.
    fn expire_status(&mut self) -> bool {
        if self.status_at.is_some_and(|at| at.elapsed() >= STATUS_TTL) {
            self.clear_status();
            true
        } else {
            false
        }
    }

    /// Cheap checks on the UI thread (three tiny queries); anything heavier runs on a worker
    /// and is applied by a later poll.
    fn poll_live_at(&mut self, now_ms: i64) -> bool {
        let mut redraw = self.expire_status();
        redraw |= self.poll_control();
        if let Some(rx) = &self.inflight {
            match rx.try_recv() {
                Ok(snap) => {
                    self.inflight = None;
                    redraw |= self.apply(snap);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    // The worker failed before answering (index open); retry on the next poll.
                    self.inflight = None;
                    self.watermark = -1;
                }
            }
        }
        redraw |= self.poll_remote();
        redraw |= self.poll_cass();
        if self.peek.is_some() {
            redraw |= self.refresh_peek();
        }
        if self.mode == Mode::Live {
            redraw |= self.poll_live_screen(now_ms);
        }
        // The board and the deck's strip read who is working and who waits from the live fold, not from file ages.
        if matches!(self.mode, Mode::List | Mode::Follow) && self.board.is_some() {
            self.poll_fold(now_ms);
            // The other machines' folds too: without them their rows fall back to file age (a fresh title
            // generator reads as running, a session waiting at its prompt as ended).
            self.poll_remote_live();
            let hosts_folded: HashSet<String> =
                self.remote_live.iter().filter(|(_, rl)| rl.ok && !rl.gated).map(|(t, _)| remote::label(t).to_string()).collect();
            let rows: Vec<(String, xai_grok_traces::live::LiveState)> = self
                .live_rows
                .iter()
                .chain(self.remote_live.values().flat_map(|rl| rl.rows.iter()))
                .map(|r| (r.session_id.clone(), r.state))
                .collect();
            let folded = self.live_folded;
            if let Some(board) = self.board.as_mut() {
                redraw |= board.set_live_hosts(rows, folded, hosts_folded);
            }
        }
        if self.mode == Mode::List
            && let Some(board) = self.board.as_mut()
        {
            redraw |= board.poll(&self.shown_roots, &self.hosts, self.index.as_ref().map(|i| i.db_path()));
        }
        if let Some(f) = &mut self.follow_view {
            redraw |= f.poll(now_ms);
        }
        let Some(index) = &self.index else { return redraw };
        let mark = index.receipts_watermark().unwrap_or(self.watermark);
        let live = index.last_receipt_at().ok().flatten().is_some_and(|at| now_ms - at < RECEIPT_WINDOW_MS);
        let health = index.health();
        redraw |= live != self.live || health != self.health;
        (self.live, self.health) = (live, health);
        // `grok live` never shows the ledger: its refresh runs only for an open trajectory.
        let ledger_idle = self.standalone && self.mode == Mode::Live;
        // Periodically requery even without new receipts so hookless/no-PID sessions refresh and expire cleanly.
        const LEDGER_REFRESH: Duration = Duration::from_secs(15);
        let refresh_due = mark != self.watermark || self.last_refresh.elapsed() >= LEDGER_REFRESH;
        if refresh_due && self.inflight.is_none() && !ledger_idle {
            self.watermark = mark;
            self.spawn_refresh();
        }
        redraw
    }

    /// Requery the ledger (and the open trajectory if it may have grown) off the UI thread.
    fn spawn_refresh(&mut self) {
        let Some(index) = &self.index else { return };
        self.last_refresh = Instant::now();
        let path = index.db_path().to_path_buf();
        let req = Request {
            generation: self.generation,
            sessions: self.session_filter(),
            browse: self.roots_only(),
            open: (self.mode != Mode::List).then(|| self.session.as_ref().map(|s| (s.id.clone(), s.event_count))).flatten(),
            events: self.event_filter(),
        };
        let (tx, rx) = mpsc::channel();
        self.inflight = Some(rx);
        std::thread::spawn(move || {
            if let Ok(index) = TraceIndex::open(&path) {
                let _ = tx.send(run_request(&index, req));
            }
        });
    }

    /// Install a worker snapshot unless the user changed filters since it was requested.
    fn apply(&mut self, snap: Snapshot) -> bool {
        if snap.generation != self.generation {
            // Filters moved on while it ran; make the next poll request again.
            self.watermark = -1;
            return false;
        }
        if let Ok((sessions, children)) = snap.ledger {
            // Follow the selected row wherever it moved.
            let keep = self.selected_key();
            (self.sessions, self.children) = (sessions, children);
            self.rebuild_ledger();
            self.keep_selection(keep);
        }
        if let Some(t) = snap.trajectory
            && self.mode != Mode::List
            && self.session.as_ref().is_some_and(|s| s.id == t.session_id)
        {
            // Follow the bottom if the user was there. Follow mode pins there whenever events grew.
            let at_bottom = self.sel_pos() + 1 >= self.oshown.len();
            let had = self.events.len();
            self.install_trajectory(t.rows, t.session, t.children);
            if at_bottom || (self.follow && self.events.len() > had) {
                self.goto(self.oshown.len().saturating_sub(1));
            }
        }
        true
    }

    /// Re-query the ledger (and the open trajectory) from the index.
    pub fn refresh(&mut self) {
        self.reload_sessions();
        if self.mode != Mode::List {
            self.load_events();
        }
    }

    /// Roots-only, trivial-hidden tree view; searching or `a` flattens to every session.
    fn browse(&self) -> bool {
        !self.show_all && self.query.is_empty()
    }

    /// The tree view nests children; the active and error filters list matches flat, so a
    /// child that matches is not lost behind a parent that does not.
    fn roots_only(&self) -> bool {
        self.browse() && !self.active_only && !self.errors_only
    }

    fn session_filter(&self) -> SessionFilter {
        let browse = self.browse();
        SessionFilter {
            source: tab_source(self.source_tab).map(str::to_string),
            text: (!self.query.is_empty()).then(|| self.query.clone()),
            deep: self.deep,
            errors_only: self.errors_only,
            active_only: self.active_only,
            sort: self.sort,
            limit: PAGE,
            roots_only: self.roots_only(),
            hide_trivial: browse,
            ..Default::default()
        }
    }

    fn event_filter(&self) -> EventFilter {
        EventFilter {
            text: (!self.event_query.is_empty()).then(|| self.event_query.clone()),
            errors_only: self.event_errors_only,
            tool: self.tool_filter.and_then(|i| self.tools.get(i).cloned()),
            include_noise: self.include_noise,
            since_line: None,
            limit: EVENT_PAGE,
            offset: 0,
        }
    }

    fn reload_sessions(&mut self) {
        let Some(index) = &self.index else { return };
        self.generation += 1;
        self.health = index.health();
        match query_ledger(index, &self.session_filter(), self.roots_only()) {
            Ok((sessions, children)) => (self.sessions, self.children) = (sessions, children),
            Err(e) => self.set_status(format!("query failed: {e}")),
        }
        self.rebuild_ledger();
    }

    fn rebuild_ledger(&mut self) {
        let browse = self.roots_only();
        let local_ok = self.host_filter <= 1;
        let (remote_roots, remote_kids) = if self.host_filter == 1 { (Vec::new(), HashMap::new()) } else { self.remote_view(browse) };
        let mut roots = if local_ok { self.sessions.clone() } else { Vec::new() };
        let mut kids = if local_ok { self.children.clone() } else { HashMap::new() };
        if !remote_roots.is_empty() {
            roots.extend(remote_roots);
            sort_rows(&mut roots, self.sort);
            if browse && self.sort == Sort::Updated {
                let running = |r: &SessionRow, k: &HashMap<String, Vec<SessionRow>>| {
                    r.status == Status::Active || k.get(&r.id).is_some_and(|c| c.iter().any(|c| c.status == Status::Active))
                };
                let all: HashMap<String, Vec<SessionRow>> = kids.iter().chain(remote_kids.iter()).map(|(k, v)| (k.clone(), v.clone())).collect();
                roots.sort_by_key(|r| !running(r, &all));
            }
        }
        kids.extend(remote_kids);
        let mut flat = Flatten { kids: &kids, all_kids: &self.kids_all, tree: Vec::new(), nodes: Vec::new(), seen: HashSet::new() };
        for r in &roots {
            flat.session(r, None, Vec::new());
        }
        (self.tree, self.nodes) = flat.finish();
        (self.shown_roots, self.shown_children) = (roots, kids);
        self.fold_defaults();
        self.relist(None);
    }

    /// Drops fold state for nodes that left the tree. A parent below the roots starts collapsed
    /// the first time it appears; after that its fold is whatever the user left it.
    fn fold_defaults(&mut self) {
        self.folds.retain(&self.tree);
        {
            let live: HashSet<&str> = self.tree.nodes.iter().map(|n| n.key.as_str()).collect();
            self.fold_seen.retain(|k| live.contains(k.as_str()));
        }
        for i in 0..self.tree.nodes.len() {
            let Some(node) = self.tree.nodes.get(i) else { continue };
            if node.depth == 0 || !self.tree.has_children(i) || self.fold_seen.contains(node.key.as_str()) {
                continue;
            }
            self.folds.collapse(&self.tree, i);
            self.fold_seen.insert(node.key.clone());
        }
    }

    /// Recomputes the visible ledger from the fold state. `keep` is the key to stay on, if still shown;
    /// otherwise the index is clamped.
    fn relist(&mut self, keep: Option<String>) {
        self.ledger = self.tree.visible(&self.folds);
        self.selected = keep.and_then(|k| self.position_of(&k)).unwrap_or(self.selected.min(self.ledger.len().saturating_sub(1)));
    }

    /// Re-lists after a fold change on `node`, keeping the selection on it or on its nearest ancestor still shown.
    fn refold(&mut self, node: usize) {
        let shown = self.tree.visible(&self.folds);
        let mut at = Some(node);
        while let Some(i) = at {
            if shown.contains(&i) {
                break;
            }
            at = self.tree.nodes.get(i).and_then(|n| n.parent);
        }
        let keep = at.and_then(|i| self.tree.nodes.get(i)).map(|n| n.key.clone());
        self.relist(keep);
    }

    /// Selects the line for `key`, or the nearest ancestor of it that is still shown (a `+N more` row, or a
    /// session that left the filter). Leaves the selection alone when the key is unknown.
    fn keep_selection(&mut self, key: Option<String>) {
        let mut at = key.and_then(|k| self.tree.nodes.iter().position(|n| n.key == k));
        while let Some(i) = at {
            if let Some(pos) = self.ledger.iter().position(|&n| n == i) {
                self.selected = pos;
                return;
            }
            at = self.tree.nodes.get(i).and_then(|n| n.parent);
        }
    }

    fn selected_node(&self) -> Option<usize> {
        self.ledger.get(self.selected).copied()
    }

    /// Key of the selected line: a session id, or the `+N more` key.
    fn selected_key(&self) -> Option<String> {
        self.selected_node().and_then(|n| self.tree.nodes.get(n)).map(|n| n.key.clone())
    }

    fn position_of(&self, key: &str) -> Option<usize> {
        self.ledger.iter().position(|&n| self.tree.nodes.get(n).is_some_and(|x| x.key == key))
    }

    /// Applies a fold op to the selected node. False when it changed nothing.
    fn fold_with(&mut self, op: impl FnOnce(&mut FoldState<String>, &FoldTree<String>, usize)) -> bool {
        let Some(node) = self.selected_node() else { return false };
        let before = self.folds.clone();
        op(&mut self.folds, &self.tree, node);
        if self.folds == before {
            return false;
        }
        self.refold(node);
        true
    }

    /// `h` / `←`: collapse the selected node; on a leaf or an already collapsed node, select its parent.
    fn collapse_selected(&mut self) -> bool {
        let Some(node) = self.selected_node() else { return false };
        let before = self.folds.clone();
        match self.folds.collapse(&self.tree, node) {
            Some(parent) => {
                self.refold(parent);
                true
            }
            None if self.folds != before => {
                self.refold(node);
                true
            }
            None => false,
        }
    }

    /// `e` / Space.
    fn toggle_selected(&mut self) -> bool {
        self.fold_with(|f, t, n| f.toggle(t, n))
    }

    /// `→` / `l`: expand the selected node. On a node that is already open, or on `+N more`, show the overflow.
    fn expand_selected(&mut self) -> bool {
        if let Some(parent) = self.selected_more() {
            return self.show_more(parent);
        }
        let Some(node) = self.selected_node() else { return false };
        if self.fold_with(|f, t, n| f.expand(t, n)) {
            return true;
        }
        let id = match self.nodes.get(node).map(|n| &n.item) {
            Some(Item::Row { row }) => row.id.clone(),
            _ => return false,
        };
        let overflow = self.shown_children.get(&id).is_some_and(|k| k.len() > MAX_KIDS) && !self.kids_all.contains(&id);
        overflow && self.show_more(id)
    }

    /// The parent of the selected `+N more` row.
    fn selected_more(&self) -> Option<String> {
        match &self.nodes.get(self.selected_node()?)?.item {
            Item::More { parent, .. } => Some(parent.clone()),
            Item::Row { .. } => None,
        }
    }

    /// Shows every child of `parent` past the `MAX_KIDS` cut. Index clamping keeps the cursor on the first revealed child.
    fn show_more(&mut self, parent: String) -> bool {
        if !self.kids_all.insert(parent) {
            return false;
        }
        self.rebuild_ledger();
        true
    }

    /// Remote rows that pass the ledger filters; when browsing, grouped into roots and children.
    fn remote_view(&self, browse: bool) -> (Vec<SessionRow>, HashMap<String, Vec<SessionRow>>) {
        let tab = tab_source(self.source_tab);
        let q = self.query.to_lowercase();
        let host = self.host_filter.checked_sub(2).and_then(|i| self.hosts.get(i)).map(|t| remote::label(t).to_string());
        let rows: Vec<&SessionRow> = self
            .remote_rows
            .values()
            .flatten()
            .filter(|r| tab.is_none_or(|t| r.source == t))
            .filter(|r| host.as_deref().is_none_or(|h| r.host.as_deref() == Some(h)))
            .filter(|r| !self.errors_only || r.error_count > 0)
            .filter(|r| !self.active_only || r.status == Status::Active)
            .filter(|r| {
                q.is_empty()
                    || [Some(&r.title), r.label.as_ref(), r.cwd.as_ref(), r.model.as_ref(), Some(&r.source)].into_iter().flatten().any(|f| f.to_lowercase().contains(&q))
            })
            .collect();
        if !browse {
            return (rows.into_iter().cloned().collect(), HashMap::new());
        }
        let ids: HashSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        let (mut roots, mut kids) = (Vec::new(), HashMap::<String, Vec<SessionRow>>::new());
        for r in rows {
            match r.parent_id.as_deref().filter(|p| ids.contains(p)) {
                Some(p) => kids.entry(p.to_string()).or_default().push(r.clone()),
                None => roots.push(r.clone()),
            }
        }
        for v in kids.values_mut() {
            v.sort_by_key(|c| c.started_at);
        }
        (roots, kids)
    }

    pub fn selected_session(&self) -> Option<&SessionRow> {
        match &self.nodes.get(self.selected_node()?)?.item {
            Item::Row { row } => Some(row),
            Item::More { .. } => None,
        }
    }

    /// Enter on `+N more` expands it; on anything else it does nothing here.
    fn expand_selected_more(&mut self) -> bool {
        match self.selected_more() {
            Some(parent) => self.show_more(parent),
            None => false,
        }
    }

    /// (active, failed, total) over everything loaded, children included.
    fn counts(&self) -> (usize, usize, usize) {
        let all = || self.shown_roots.iter().chain(self.shown_children.values().flatten());
        (all().filter(|s| s.status == Status::Active).count(), all().filter(|s| s.failed).count(), all().count())
    }

    pub fn finish_scan(&mut self, summary: String) {
        self.scanning = false;
        if !summary.is_empty() {
            self.set_status(summary);
        }
        self.refresh();
    }

    pub fn report_copy(&mut self, delivery: &crate::clipboard::CopyDelivery) {
        match (self.copy_note.take(), delivery) {
            (Some(cmd), crate::clipboard::CopyDelivery::Clipboard { .. }) => self.set_status(format!("copied: {cmd}")),
            _ => self.set_status(delivery.toast_message().into_owned()),
        }
    }

    /// Enter on a past local Claude, Pi, dpi, Codex or grok row opens the read-only session view instead of the trajectory; a live one is followed.
    fn past_to_open(&self) -> Option<SessionRow> {
        if self.selected_live() {
            return None;
        }
        self.selected_session().filter(|s| s.host.is_none() && matches!(s.source.as_str(), "claude" | "pi" | "dpi" | "codex" | "grok")).cloned()
    }

    /// Enter on a live row of a live-feed harness (this machine or another) opens the session view.
    fn live_to_open(&self) -> Option<SessionRow> {
        let row = self.selected_session()?;
        (row.status == Status::Active && matches!(row.source.as_str(), "claude" | "pi" | "dpi" | "codex")).then(|| row.clone())
    }

    /// Enter on a live local row follows it instead of opening its trajectory.
    fn selected_live(&self) -> bool {
        self.index.is_some() && self.selected_session().is_some_and(|s| s.host.is_none() && s.status == Status::Active)
    }

    /// `f` / Enter on a live row: tail the selected session in process.
    fn open_follow(&mut self) -> bool {
        let Some(row) = self.selected_session().cloned() else { return false };
        self.open_follow_row(row)
    }

    /// Whether the modal is currently on the follow deck itself (not a payload opened from it).
    pub(crate) fn on_deck(&self) -> bool {
        self.mode == Mode::Follow
    }

    /// Tail `row` in process. A session on another machine stays on the list: Enter there copies it into grok's view.
    pub(crate) fn open_follow_row(&mut self, row: SessionRow) -> bool {
        if row.host.is_some() {
            self.set_status("follow runs on this machine only; open the row instead");
            return true;
        }
        let Some(index) = &self.index else { return false };
        let id = row.id.clone();
        self.follow_view = Some(Follow::open(index.db_path().to_path_buf(), row));
        self.follow_return = false;
        self.mode = Mode::Follow;
        if let Some(b) = self.board.as_mut() {
            b.select_id(id);
        }
        true
    }

    fn leave_follow(&mut self) {
        self.follow_view = None;
        self.follow_return = false;
        self.mode = Mode::List;
    }

    /// Running sessions other than `current`, each parent then its running subagents: grok's view's "Also live" strip.
    pub(crate) fn live_others(&self, current: &str) -> Vec<SessionRow> {
        if self.board.as_ref().is_some_and(|b| !b.prefs.strip) {
            return Vec::new();
        }
        deck::roster(&self.shown_roots, &self.shown_children, self.board.as_ref().map(|b| &b.live)).into_iter().filter(|r| r.id != current).collect()
    }

    /// The running session on this machine after `current` (before it with `back`): Tab in grok's view.
    pub(crate) fn next_live(&self, current: &str, back: bool) -> Option<SessionRow> {
        let agents = deck::roster(&self.shown_roots, &self.shown_children, self.board.as_ref().map(|b| &b.live));
        deck::next_local(&agents, current, back).map(|i| agents[i].clone())
    }

    /// Ids of live sessions at their prompt, for the strip's `○`.
    pub(crate) fn waiting_ids(&self) -> HashSet<String> {
        deck::waiting_ids(self)
    }

    /// Apply the saved `[ui] traces_views` to the board.
    pub fn set_view_prefs(&mut self, saved: &str) {
        if let Some(b) = self.board.as_mut() {
            b.set_prefs(views_popup::ViewPrefs::parse(saved));
        }
    }

    /// The rows the list shows, set directly by tests that have no index.
    #[cfg(test)]
    pub(crate) fn set_shown_for_test(&mut self, roots: Vec<SessionRow>, kids: HashMap<String, Vec<SessionRow>>) {
        self.shown_roots = roots;
        self.shown_children = kids;
    }

    /// Open `row` as Enter on the sessions list does, the list selecting it for when the view closes.
    pub(crate) fn open_row(&mut self, row: SessionRow) -> InputOutcome {
        if let Some(b) = self.board.as_mut() {
            b.select_id(row.id.clone());
        }
        board::open(self, row)
    }

    /// Enter on the highlighted call or prompt: its full payload, back to the follow screen on Esc.
    fn follow_inspect(&mut self) -> bool {
        let (Some(index), Some(f)) = (&self.index, &self.follow_view) else { return false };
        let Some((agent, call)) = f.selected_call() else {
            let Some((text, _)) = f.selected_prompt() else { return false };
            let text = text.to_string();
            self.raw = Some(text.clone());
            self.raw_source = None;
            self.payload.open(Some(Ok(text)), Shape::Prose);
            self.raw_scroll = 0;
            self.follow_return = true;
            self.mode = Mode::Inspector;
            return true;
        };
        let (agent, call) = (agent.to_string(), call.clone());
        if call.line < 0 {
            self.set_status("waiting for the transcript to reach this call");
            return true;
        }
        let fetch = |l: i64| index.raw_line(&agent, l).map_err(|e| e.to_string());
        self.raw = Some(pretty(fetch(call.line)));
        self.raw_source = fetch(call.line).ok().flatten();
        let body = compose_body(fetch(call.line), call.result.as_ref().filter(|r| r.line >= 0).map(|r| (fetch(r.line), !r.ok)));
        self.payload.open(Some(body), Shape::Call);
        self.raw_scroll = 0;
        self.follow_return = true;
        self.mode = Mode::Inspector;
        true
    }

    /// `O` in the deck: the highlighted call's hooks in the inspector, each run with its command, stdout and stderr.
    /// Esc comes back to the deck.
    pub(super) fn follow_hook_popup(&mut self) -> bool {
        let Some(f) = self.follow_view.as_ref() else { return false };
        if f.selected_call().is_none() {
            self.set_status("O opens a call's hooks: highlight a call first");
            return true;
        }
        let Some(text) = f.hook_report() else {
            self.set_status("no hooks recorded for this call");
            return true;
        };
        self.raw = Some(text.clone());
        self.raw_source = None;
        self.payload.open(Some(Ok(text)), Shape::Prose);
        self.raw_scroll = 0;
        self.follow_return = true;
        self.mode = Mode::Inspector;
        true
    }

    /// `f` on a subagent's row (or the `Agent` row that dispatched it): follow that subagent alone. False when the
    /// highlighted row is a root row or nothing is highlighted (true when that cleared a stale note, so it is redrawn).
    pub(super) fn follow_into(&mut self) -> bool {
        let Some(f) = self.follow_view.as_mut() else { return false };
        let stale = f.note.take().is_some();
        let Some(agent) = f.cursor_agent().map(str::to_string) else { return stale };
        let session = f.session_of(&agent);
        let find = |id: &str| self.index.as_ref().and_then(|i| i.session(id).ok().flatten());
        match find(&agent).or_else(|| session.and_then(|s| find(&s))) {
            Some(row) => self.open_follow_row(row),
            None => {
                if let Some(f) = self.follow_view.as_mut() {
                    f.note = Some("no transcript yet".to_string());
                }
                true
            }
        }
    }

    /// `p` in a subagent's follow: the parent's follow, the cursor on the `Agent` row that spawned it. False in a root session.
    pub(super) fn follow_parent(&mut self) -> bool {
        let Some(f) = self.follow_view.as_mut() else { return false };
        let stale = f.note.take().is_some();
        let Some(pid) = f.root.parent_id.clone() else { return stale };
        let want = (f.root.label.clone().unwrap_or_default(), f.root.started_at);
        let Some(parent) = self.index.as_ref().and_then(|i| i.session(&pid).ok().flatten()) else {
            if let Some(f) = self.follow_view.as_mut() {
                f.note = Some("parent not indexed".to_string());
            }
            return true;
        };
        if self.open_follow_row(parent)
            && let Some(f) = self.follow_view.as_mut().filter(|f| f.root.id == pid)
        {
            f.want = Some(want);
        }
        true
    }

    /// `o` on the follow screen: the session's trajectory.
    fn follow_trajectory(&mut self) {
        let Some(row) = self.follow_view.take().map(|f| f.root) else { return };
        self.follow_return = false;
        self.trail.clear();
        self.live_return = false;
        self.open_session(row);
    }

    fn open_selected(&mut self) {
        let Some(row) = self.selected_session().cloned() else { return };
        self.trail.clear();
        self.live_return = false;
        self.open_session(row);
    }

    fn open_session(&mut self, row: SessionRow) {
        self.close_peek();
        let remote = row.host.is_some();
        self.parent_name = match (&self.index, &row.parent_id) {
            _ if remote => row.parent_id.as_deref().and_then(|pid| self.remote_rows.values().flatten().find(|r| r.id == pid)).map(clean_name),
            (Some(i), Some(pid)) => i.session(pid).ok().flatten().map(|p| clean_name(&p)),
            _ => None,
        };
        self.session = Some(row);
        self.sel = None;
        self.follow = false;
        self.reveal = None;
        self.event_scroll = 0;
        self.anchor = None;
        self.bodies.clear();
        self.body_pending.clear();
        self.body_failed.clear();
        // Folds belong to one session: a new one starts with its defaults.
        self.ofolds = FoldState::new();
        self.oseen.clear();
        self.filter_seen = FilterSig::default();
        self.event_errors_only = false;
        self.event_query.clear();
        self.tool_filter = None;
        self.remote_all.clear();
        self.remote_loading = false;
        self.remote_ev = None;
        self.tools = match (&self.index, &self.session) {
            _ if remote => Vec::new(),
            (Some(i), Some(s)) => i.facets(&s.id).map(|f| f.tools.into_iter().map(|(t, _)| t).collect()).unwrap_or_default(),
            _ => Vec::new(),
        };
        self.mode = Mode::Trajectory;
        self.load_events();
    }

    /// Esc in a trajectory: back up the dispatch trail, else to the ledger.
    fn leave_trajectory(&mut self) {
        self.close_peek();
        if let Some(t) = self.trail.pop() {
            self.open_session(t.session);
            // Back where we left: the same folds and row. The row's ancestors open so it shows.
            self.ofolds = t.folds;
            self.oseen = t.seen;
            self.reveal = t.sel.clone();
            self.sel = t.sel;
            self.rebuild_outline();
        } else {
            self.mode = if self.live_return {
                Mode::Live
            } else {
                Mode::List
            };
            self.session = None;
            self.set_events(Vec::new());
            self.remote_loading = false;
            self.remote_ev = None;
            if std::mem::take(&mut self.live_return) {
                self.kick_fold(now_ms());
            }
        }
    }

    fn load_events(&mut self) {
        self.generation += 1;
        if self.session.as_ref().is_some_and(|s| s.host.is_some()) {
            return self.load_remote_events();
        }
        let loaded = {
            let (Some(index), Some(session)) = (&self.index, &self.session) else { return };
            query_trajectory(index, &session.id, &self.event_filter())
        };
        match loaded {
            Ok((rows, session, children)) => self.install_trajectory(rows, session, children),
            Err(e) => self.set_status(format!("query failed: {e}")),
        }
    }

    fn install_trajectory(&mut self, rows: Vec<EventRow>, session: Option<SessionRow>, children: Vec<SessionRow>) {
        self.set_events(rows);
        if session.is_some() {
            self.session = session;
        }
        self.session_children = children;
        self.dispatch_child = self.match_dispatches();
    }

    /// Keeps every loaded event; a tool result right after a call (unless noise is shown) is hidden
    /// and recorded on that call row as `folded`. Then rebuilds the outline.
    fn set_events(&mut self, rows: Vec<EventRow>) {
        let mut folded: Vec<Option<Fold>> = vec![None; rows.len()];
        let mut hidden = vec![false; rows.len()];
        let mut last: Option<usize> = None;
        for (i, e) in rows.iter().enumerate() {
            let call = last.filter(|&j| rows.get(j).is_some_and(is_call) && folded.get(j).is_some_and(Option::is_none));
            match call {
                Some(j) if !self.include_noise && is_result(e) => {
                    if let Some(f) = folded.get_mut(j) {
                        *f = Some(Fold { error: e.is_error, detail: e.detail.clone() });
                    }
                    if let Some(h) = hidden.get_mut(i) {
                        *h = true;
                    }
                }
                _ => last = Some(i),
            }
        }
        (self.events, self.folded, self.hidden) = (rows, folded, hidden);
        self.rebuild_outline();
    }

    // ---- trajectory outline: rows, folds, selection, bodies ----

    fn filtering(&self) -> bool {
        !self.event_query.is_empty() || self.event_errors_only || self.tool_filter.is_some()
    }

    fn key_at(&self, node: usize) -> Option<&OutlineKey> {
        self.outline.nodes.get(node).map(|n| &n.key)
    }

    /// Fold mark before an outline row: `› ` collapsed, `⌄ ` expanded, two spaces when there is nothing to fold.
    fn fold_mark(&self, node: usize) -> String {
        match self.key_at(node) {
            Some(key) if self.outline.has_children(node) => {
                let glyph = if self.ofolds.is_collapsed(key) { crate::glyphs::chevron() } else { crate::glyphs::chevron_down() };
                format!("{glyph} ")
            }
            _ => "  ".to_string(),
        }
    }

    /// Position of the selected row in `oshown`; the first row when nothing is selected.
    fn sel_pos(&self) -> usize {
        let Some(key) = self.sel.clone() else {
            return 0;
        };
        let key = self.canon(key);
        self.oshown
            .iter()
            .position(|&n| self.key_at(n) == Some(&key))
            .unwrap_or(0)
    }

    /// Selects the visible row at `pos`. A row of height 0 is not landable: search continues in the
    /// direction of travel, then the other way.
    fn goto(&mut self, pos: usize) {
        let pos = self.skip_unshown(pos);
        self.sel = self.oshown.get(pos).and_then(|&n| self.key_at(n)).cloned();
    }

    fn step(&mut self, delta: isize) {
        let mut pos = self.sel_pos();
        move_sel(&mut pos, self.oshown.len(), delta);
        self.goto(pos);
    }

    fn session_active(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.status == Status::Active)
    }

    /// Screen lines of shown row `pos` from the last render. Until that render matches `oshown`, every
    /// row counts as one line so a fold does not skip on stale heights.
    fn shown_height(&self, pos: usize) -> usize {
        if self.row_h.len() != self.oshown.len() {
            return 1;
        }
        self.row_h.get(pos).copied().unwrap_or(1)
    }

    /// `pos`, or the nearest shown row that draws at least one line.
    fn skip_unshown(&self, pos: usize) -> usize {
        let len = self.oshown.len();
        if len == 0 {
            return 0;
        }
        let pos = pos.min(len - 1);
        if self.shown_height(pos) > 0 {
            return pos;
        }
        let origin = self.sel_pos().min(len - 1);
        let dir: isize = if pos > origin { 1 } else { -1 };
        self.walk_shown(pos, dir)
            .or_else(|| self.walk_shown(pos, -dir))
            .unwrap_or(pos)
    }

    /// The next shown row in direction `dir` whose height is not 0.
    fn walk_shown(&self, start: usize, dir: isize) -> Option<usize> {
        let len = self.oshown.len() as isize;
        let mut i = start as isize + dir;
        while i >= 0 && i < len {
            if self.shown_height(i as usize) > 0 {
                return Some(i as usize);
            }
            i += dir;
        }
        None
    }

    /// Remembers `heights` for selection. A selection sitting on a height-0 row moves off it.
    fn note_heights(&mut self, heights: &[usize]) {
        self.row_h = heights.to_vec();
        let pos = self.sel_pos();
        if self.row_h.get(pos).copied() == Some(0) {
            self.goto(pos);
        }
    }

    /// Event index of the selected row: a turn's opener (its prompt rows too), a run's first call, or the row's own event.
    fn selected_event(&self) -> Option<usize> {
        match self.outline_items.get(*self.oshown.get(self.sel_pos())?)? {
            OutlineItem::Turn { event, .. } | OutlineItem::Run { first: event, .. } => Some(*event),
            OutlineItem::Event(i) | OutlineItem::Body(i) => Some(*i),
            OutlineItem::Prompt(i) | OutlineItem::PromptMore(i) | OutlineItem::PromptRest(i) => {
                Some(*i)
            }
        }
    }

    /// A visible event failed: its own `is_error`, or a tool result folded onto that call.
    /// Hidden rows are skipped; their failure is already on the call they fold into.
    fn event_failed(&self, i: usize) -> bool {
        if self.hidden.get(i).copied().unwrap_or(false) {
            return false;
        }
        let folded = self.folded.get(i).and_then(|f| f.as_ref()).is_some_and(|f| f.error);
        self.events.get(i).is_some_and(|e| e.is_error) || folded
    }

    /// `!` next error, `*` previous, wrapping. Status is `error K/N`, or `no errors` with no move.
    fn jump_error(&mut self, forward: bool) {
        let errors: Vec<usize> = (0..self.events.len()).filter(|&i| self.event_failed(i)).collect();
        let n = errors.len();
        if n == 0 {
            self.set_status("no errors".to_string());
            return;
        }
        let cur = self.selected_event();
        let at = if forward {
            let start = cur.unwrap_or(usize::MAX);
            errors.iter().position(|&i| i > start).unwrap_or(0)
        } else {
            let start = cur.unwrap_or(0);
            errors.iter().rposition(|&i| i < start).unwrap_or(n - 1)
        };
        let Some(&i) = errors.get(at) else { return };
        self.focus_event(i);
        self.set_status(format!("error {}/{n}", at + 1));
    }

    /// Reveals event `i` (expanding collapsed ancestors) and selects that outline row by key.
    fn focus_event(&mut self, i: usize) {
        let Some(node) = self
            .outline_items
            .iter()
            .position(|it| matches!(it, OutlineItem::Event(ev) if *ev == i))
        else {
            return;
        };
        let Some(key) = self.key_at(node).cloned() else { return };
        self.reveal(&key);
        self.reshow(node);
    }

    /// The key a stored selection means now: an opener's event row is folded into its turn row, and a
    /// prompt row that is no longer in the outline falls back to its turn.
    fn canon(&self, key: OutlineKey) -> OutlineKey {
        let line = match &key {
            OutlineKey::Ev(l) if self.opener_lines.contains(l) => return OutlineKey::Turn(*l),
            OutlineKey::Prompt(l) | OutlineKey::PromptMore(l) | OutlineKey::PromptRest(l)
                if self.opener_lines.contains(l) && !self.outline.nodes.iter().any(|n| n.key == key) =>
            {
                *l
            }
            _ => return key,
        };
        OutlineKey::Turn(line)
    }

    /// The turn row above outline node `node` (or the node itself): its event index and counts.
    fn owning_turn(&self, node: usize) -> Option<(usize, usize, usize, usize)> {
        let mut at = Some(node);
        while let Some(i) = at {
            if let Some(OutlineItem::Turn {
                event,
                tools,
                msgs,
                errors,
                ..
            }) = self.outline_items.get(i)
            {
                return Some((*event, *tools, *msgs, *errors));
            }
            at = self.outline.nodes.get(i).and_then(|x| x.parent);
        }
        None
    }

    /// Continuation rows of event `ev`'s prompt past its turn header, wrapped to `text_w` cells (the text
    /// cell, which starts at the turn's mark). Empty when the header holds the whole prompt, or the width
    /// is not measured yet. The full text is the cached body, else the index text.
    fn prompt_lines(
        &self,
        ev: usize,
        (tools, msgs, errors): (usize, usize, usize),
        text_w: usize,
    ) -> Vec<String> {
        let Some(e) = self.events.get(ev) else {
            return Vec::new();
        };
        if text_w == 0 {
            return Vec::new();
        }
        let (head, _) = turn_head(
            &one_line(index_text(e)),
            text_w,
            &turn_counts(tools, msgs, errors),
        );
        let rest = continuation(&head, &continuation_full(self.bodies.get(&e.line), index_text(e)));
        if rest.is_empty() {
            return Vec::new();
        }
        wrap_body(&rest, text_w.saturating_sub(MARK_W))
    }

    /// `prompt_lines` for the turn that owns outline node `node`.
    fn prompt_rows_at(&self, node: usize, text_w: usize) -> Vec<String> {
        match self.owning_turn(node) {
            Some((ev, tools, msgs, errors)) => self.prompt_lines(ev, (tools, msgs, errors), text_w),
            None => Vec::new(),
        }
    }

    /// The parts of event row `i` at outline depth `depth` on a trajectory `width` columns wide.
    fn event_head(&self, i: usize, depth: usize, width: usize) -> EventHead {
        let Some(e) = self.events.get(i) else {
            return EventHead::default();
        };
        let row_text = one_line(index_text(e));
        let (chip, age, tokens, summary_w) = event_cols(width, e, &row_text);
        let mut suffix = String::new();
        let mut failed = e.is_error;
        if let Some(c) = self.child_of(i) {
            suffix.push_str(&format!(
                "→ {} {}",
                truncate_str(&clean_name(c), 28),
                status_symbol(c)
            ));
        }
        if let Some(Some(f)) = self.folded.get(i) {
            failed |= f.error;
            if !suffix.is_empty() {
                suffix.push(' ');
            }
            suffix.push_str(if f.error { "✗" } else { "✓" });
            if f.error
                && let Some(d) = f.detail.as_deref().filter(|d| !d.is_empty())
            {
                suffix.push_str(&format!(" {}", truncate_str(&one_line(d), 24)));
            }
        }
        if echoed(&suffix, &row_text) {
            suffix.clear();
        }
        let suffix_w = suffix.width().min(summary_w / 2);
        let body_w = summary_w.saturating_sub(if suffix_w > 0 { suffix_w + 1 } else { 0 });
        let title = if is_call(e) && !text_has_title(&e.title, &row_text) {
            format!("{}  ", e.title)
        } else {
            String::new()
        };
        let head = first_line(
            &row_text,
            body_w.saturating_sub(2 * depth + MARK_W + title.width()),
        );
        EventHead {
            title,
            head,
            suffix,
            suffix_w,
            body_w,
            failed,
            chip,
            age,
            tokens,
        }
    }

    /// `y` in the events view: the highlighted row's text. A turn or prompt row is its prompt; a call its command,
    /// a rule and its output (read off this machine's index); anything else its full text.
    fn selected_event_text(&self) -> Option<String> {
        if let Some(t) = self.turn_prompt_text() {
            return Some(t);
        }
        let e = self.events.get(self.selected_event()?)?;
        if (is_call(e) || is_result(e))
            && let (Some(index), Some(session)) = (&self.index, &self.session)
            && session.host.is_none()
            && let Some((call, _)) = self.payload_target()
        {
            let fetch = |l: i64| index.raw_line(&session.id, l).map_err(|e| e.to_string());
            if let Ok(text) = compose_body(fetch(call), self.payload_result().map(|(l, error)| (fetch(l), error))) {
                return Some(text);
            }
        }
        Some(self.bodies.get(&e.line).cloned().unwrap_or_else(|| index_text(e).to_string())).filter(|t| !t.trim().is_empty())
    }

    /// Full text of the turn a turn or prompt row belongs to (for `y`): the cached body, else the index text.
    fn turn_prompt_text(&self) -> Option<String> {
        let &n = self.oshown.get(self.sel_pos())?;
        let on_prompt = matches!(
            self.outline_items.get(n)?,
            OutlineItem::Turn { .. }
                | OutlineItem::Prompt(_)
                | OutlineItem::PromptMore(_)
                | OutlineItem::PromptRest(_)
        );
        if !on_prompt {
            return None;
        }
        let (ev, ..) = self.owning_turn(n)?;
        let e = self.events.get(ev)?;
        Some(
            self.bodies
                .get(&e.line)
                .cloned()
                .unwrap_or_else(|| index_text(e).to_string()),
        )
    }

    /// Rebuilds the outline from `events`. The selection stays on its key when that row is still
    /// shown, else on the row at the old position.
    fn rebuild_outline(&mut self) {
        let pos = self.sel_pos();
        let w = self.outline_w;
        let (tree, items) =
            traces_outline::outline(&self.events, &self.hidden, |ev, tools, msgs, errors| {
                self.prompt_lines(ev, (tools, msgs, errors), w).len()
            });
        (self.outline, self.outline_items) = (tree, items);
        self.opener_lines = self
            .outline_items
            .iter()
            .filter_map(|it| match it {
                OutlineItem::Turn {
                    event,
                    opener: true,
                    ..
                } => self.events.get(*event).map(|e| e.line),
                _ => None,
            })
            .collect();
        // An empty outline (remote events still loading, or no match) keeps the folds and selection for when rows return.
        if !self.outline.nodes.is_empty() {
            self.ofolds.retain(&self.outline);
            let live: HashSet<OutlineKey> = self.outline.nodes.iter().map(|n| n.key.clone()).collect();
            self.oseen.retain(|k| live.contains(k));
        }
        // Defaults on first sight: turns open, runs and event rows closed. Under a filter, turns and runs open
        // on first sight and again when the filter itself changes, so a manual collapse survives live polls.
        let sig = self.filter_sig();
        let refilter = sig != self.filter_seen;
        self.filter_seen = sig;
        let filtering = self.filtering();
        for i in 0..self.outline.nodes.len() {
            let Some(key) = self.key_at(i).cloned() else { continue };
            if !self.outline.has_children(i) {
                continue;
            }
            let turn = matches!(key, OutlineKey::Turn(_));
            let run = matches!(key, OutlineKey::Run(_));
            let fresh = self.oseen.insert(key);
            if fresh && !turn && !(filtering && run) {
                self.ofolds.collapse(&self.outline, i);
            }
            if filtering && (turn || run) && (fresh || refilter) {
                self.ofolds.expand(&self.outline, i);
            }
        }
        // A key not found while remote events are still loading stays pending for when they arrive.
        if let Some(key) = self.reveal.take()
            && !self.reveal(&key)
            && self.events.is_empty()
        {
            self.reveal = Some(key);
        }
        self.oshown = self.outline.visible(&self.ofolds);
        self.row_h.clear();
        self.place(self.sel.clone(), pos);
    }

    /// Expands every ancestor of the outline row `key` so it is shown. False when there is no such row.
    fn reveal(&mut self, key: &OutlineKey) -> bool {
        let key = self.canon(key.clone());
        let Some(i) = self.outline.nodes.iter().position(|n| n.key == key) else {
            return false;
        };
        let mut at = self.outline.nodes.get(i).and_then(|n| n.parent);
        while let Some(p) = at {
            self.ofolds.expand(&self.outline, p);
            at = self.outline.nodes.get(p).and_then(|n| n.parent);
        }
        true
    }

    fn filter_sig(&self) -> FilterSig {
        (self.event_query.clone(), self.event_errors_only, self.tool_filter)
    }

    /// The selected row is a run of tool calls.
    fn selected_run(&self) -> bool {
        self.oshown.get(self.sel_pos()).and_then(|&n| self.outline_items.get(n)).is_some_and(|item| matches!(item, OutlineItem::Run { .. }))
    }

    /// Selects `keep` if it is shown, else the row at `pos` (clamped). With no rows shown, the selection is left as it is.
    fn place(&mut self, keep: Option<OutlineKey>, pos: usize) {
        if self.oshown.is_empty() {
            return;
        }
        let keep = keep.map(|k| self.canon(k));
        let at = keep
            .as_ref()
            .and_then(|k| self.oshown.iter().position(|&n| self.key_at(n) == Some(k)))
            .unwrap_or_else(|| pos.min(self.oshown.len().saturating_sub(1)));
        self.goto(at);
    }

    /// Re-lists the outline after a fold change on `node`, keeping the selection on it or its nearest shown ancestor.
    fn reshow(&mut self, node: usize) {
        self.oshown = self.outline.visible(&self.ofolds);
        self.row_h.clear();
        let mut at = Some(node);
        while let Some(i) = at {
            if self.oshown.contains(&i) {
                break;
            }
            at = self.outline.nodes.get(i).and_then(|n| n.parent);
        }
        let keep = at.and_then(|i| self.key_at(i)).cloned();
        let pos = self.sel_pos();
        self.place(keep, pos);
    }

    /// Applies a fold op to the selected row. False when it changed nothing.
    fn outline_fold(&mut self, op: impl FnOnce(&mut FoldState<OutlineKey>, &FoldTree<OutlineKey>, usize)) -> bool {
        let Some(&node) = self.oshown.get(self.sel_pos()) else { return false };
        let before = self.ofolds.clone();
        op(&mut self.ofolds, &self.outline, node);
        if self.ofolds == before {
            return false;
        }
        self.reshow(node);
        true
    }

    /// `h` / `←`: collapse the selected row; on a leaf or a collapsed row, select its parent.
    fn outline_collapse(&mut self) -> bool {
        let Some(&node) = self.oshown.get(self.sel_pos()) else { return false };
        let before = self.ofolds.clone();
        match self.ofolds.collapse(&self.outline, node) {
            Some(parent) => {
                self.reshow(parent);
                true
            }
            None if self.ofolds != before => {
                self.reshow(node);
                true
            }
            None => false,
        }
    }

    /// Wrapped rows per shown row (`None` for rows that are one line), `text_w` cells wide.
    fn body_rows(&self, text_w: usize) -> Vec<Option<Vec<String>>> {
        self.oshown
            .iter()
            .map(|&n| {
                let depth = self.outline.nodes.get(n).map_or(0, |x| x.depth);
                match self.outline_items.get(n) {
                    Some(OutlineItem::Body(i)) => {
                        // The event row above holds the header; its text continues under it.
                        let head = self.event_head(*i, depth.saturating_sub(1), text_w + TEXT_COL).head;
                        Some(self.body_lines(*i, &head, text_w.saturating_sub(2 * depth)))
                    }
                    Some(OutlineItem::Prompt(_)) => Some(
                        self.prompt_rows_at(n, text_w)
                            .into_iter()
                            .take(PROMPT_LEAD)
                            .collect(),
                    ),
                    Some(OutlineItem::PromptRest(_)) => Some(
                        self.prompt_rows_at(n, text_w)
                            .into_iter()
                            .skip(PROMPT_LEAD)
                            .collect(),
                    ),
                    _ => None,
                }
            })
            .collect()
    }

    /// Loads the bodies of the rows shown at `oshown` positions `from..from + height` that are not cached:
    /// local rows now, remote rows on a worker (at most `MAX_BODY_FETCHES` in flight). True when a body
    /// was cached here, so the caller should measure the rows again.
    fn ensure_bodies(&mut self, from: usize, height: usize) -> bool {
        let Some(session) = self.session.clone() else { return false };
        // (event index, its line): the body is cached by the line of the event that owns it.
        let wanted: Vec<(usize, i64)> = self
            .oshown
            .iter()
            .skip(from)
            .take(height)
            .filter_map(|&n| match self.outline_items.get(n)? {
                OutlineItem::Body(i) => self.events.get(*i).map(|e| (*i, e.line)),
                OutlineItem::Turn {
                    event,
                    opener: true,
                    ..
                } => self.events.get(*event).map(|e| (*event, e.line)),
                _ => None,
            })
            .collect();
        let mut cached = false;
        for (i, line) in wanted {
            if self.bodies.contains_key(&line) || self.body_pending.contains(&line) || self.body_failed.contains(&line) {
                continue;
            }
            let result = self.result_of(i);
            if session.host.is_some() {
                let Some(target) = self.target_for(&session) else { continue };
                if self.body_pending.len() >= MAX_BODY_FETCHES {
                    break;
                }
                self.body_pending.insert(line);
                let tx = self.body_tx.clone();
                let sid = session.id.clone();
                std::thread::spawn(move || {
                    let fetch = |l: i64| remote::fetch_raw(&target, remote::remote_id(&target, &sid), l).map_err(|e| e.to_string());
                    let text = compose_body(fetch(line), result.map(|(l, error)| (fetch(l), error)));
                    let _ = tx.send(BodyMsg { session_id: sid, line, text });
                });
            } else {
                let text = match &self.index {
                    Some(index) => {
                        let fetch = |l: i64| index.raw_line(&session.id, l).map_err(|e| e.to_string());
                        compose_body(fetch(line), result.map(|(l, error)| (fetch(l), error)))
                    }
                    None => continue,
                };
                cached |= self.settle_body(line, text);
            }
        }
        cached
    }

    /// Takes a loaded body. A failure is not cached: the row shows nothing until `l` retries it.
    fn settle_body(&mut self, line: i64, text: Result<String, String>) -> bool {
        self.body_pending.remove(&line);
        match text {
            Ok(text) => {
                if self.opener_lines.contains(&line) {
                    self.dirty_outline = true;
                }
                self.bodies.insert(line, text);
                true
            }
            Err(e) => {
                self.body_failed.insert(line);
                self.set_status(format!("(could not read #{line}: {e}, press l to retry)"));
                false
            }
        }
    }

    /// `l` on a row that did not fold: forget failed body reads so the next render reads them again.
    fn retry_bodies(&mut self) -> bool {
        if self.body_failed.is_empty() {
            return false;
        }
        self.body_failed.clear();
        if self.status.as_deref().is_some_and(|s| s.starts_with("(could not read")) {
            self.clear_status();
        }
        true
    }

    /// The result folded into event `i`'s call row: its line and whether it failed.
    fn result_of(&self, i: usize) -> Option<(i64, bool)> {
        let fold = self.folded.get(i)?.as_ref()?;
        Some((self.events.get(i + 1)?.line, fold.error))
    }

    /// The body of event `ev` at `width`, minus what its header `head` already shows: a call's command and
    /// folded result as gutter rows (`traces_body::call_rows`), anything else as wrapped text. Empty when
    /// the header already holds the text and there is no result. A placeholder until the body is read.
    fn body_lines(&self, ev: usize, head: &str, width: usize) -> Vec<String> {
        let Some(e) = self.events.get(ev) else { return traces_body::note("loading…", width) };
        match self.bodies.get(&e.line) {
            Some(text) => {
                let (own, result) = split_result(text);
                if own.trim().is_empty() && result.is_empty() {
                    return traces_body::note("(no body)", width);
                }
                let rest = continuation(head, &continuation_source(own));
                if is_call(e) || !result.is_empty() {
                    traces_body::call_rows(&rest, traces_body::section(result), width)
                } else if rest.is_empty() {
                    Vec::new()
                } else {
                    wrap_body(&rest, width)
                }
            }
            None if self.body_failed.contains(&e.line) => traces_body::note("(could not read, press l to retry)", width),
            None => traces_body::note("loading…", width),
        }
    }

    /// The child session a dispatch row (Agent/Task tool call) started, if one matches.
    fn child_of(&self, i: usize) -> Option<&SessionRow> {
        self.session_children.get(self.dispatch_child.get(i).copied().flatten()?)
    }

    /// Per event, the index into `session_children` its dispatch started. Computed once per load.
    fn match_dispatches(&self) -> Vec<Option<usize>> {
        let mut out = vec![None; self.events.len()];
        if self.session_children.is_empty() {
            return out;
        }
        let dispatches: Vec<usize> = (0..self.events.len()).filter(|&j| is_dispatch(&self.events[j])).collect();
        // Without a label match, pair the nth dispatch with the nth child when the counts agree.
        let positional = self.event_query.is_empty() && !self.event_errors_only && dispatches.len() == self.session_children.len();
        for (n, &i) in dispatches.iter().enumerate() {
            let e = &self.events[i];
            let want = norm(e.detail.as_deref().unwrap_or(&e.preview));
            let by_label = (!want.is_empty())
                .then(|| {
                    self.session_children.iter().position(|c| {
                        let l = norm(c.label.as_deref().unwrap_or_default());
                        !l.is_empty() && (l == want || l.starts_with(&want) || want.starts_with(&l))
                    })
                })
                .flatten();
            out[i] = by_label.or(positional.then_some(n));
        }
        out
    }

    fn enter_child(&mut self, child: SessionRow) {
        if let Some(session) = self.session.clone() {
            self.trail.push(Trail { session, sel: self.sel.clone(), folds: self.ofolds.clone(), seen: self.oseen.clone() });
        }
        self.open_session(child);
    }

    fn open_inspector(&mut self) {
        if self.session.as_ref().is_some_and(|s| s.host.is_some()) {
            return self.open_remote_inspector();
        }
        let Some(line) = self.selected_event().and_then(|i| self.events.get(i)).map(|e| e.line) else { return };
        let (Some(index), Some(session)) = (&self.index, &self.session) else { return };
        self.raw = Some(pretty(index.raw_line(&session.id, line).map_err(|e| e.to_string())));
        let (call, shape) = self.payload_target().unwrap_or((line, Shape::Prose));
        let result = self.payload_result();
        let fetch = |l: i64| index.raw_line(&session.id, l).map_err(|e| e.to_string());
        let body = compose_body(fetch(call), result.map(|(l, error)| (fetch(l), error)));
        self.payload.open(Some(body), shape);
        self.raw_scroll = 0;
        self.mode = Mode::Inspector;
    }

    /// The line the payload view reads and its shape: the selected event, or the call whose folded result it is.
    fn payload_target(&self) -> Option<(i64, Shape)> {
        let i = self.selected_event()?;
        let e = self.events.get(i)?;
        if is_result(e) && i > 0 && self.result_of(i - 1).is_some_and(|(l, _)| l == e.line) {
            return Some((self.events.get(i - 1)?.line, Shape::Call));
        }
        Some((e.line, if is_call(e) { Shape::Call } else if is_result(e) { Shape::Result } else { Shape::Prose }))
    }

    /// The result folded into the payload's call, if any.
    fn payload_result(&self) -> Option<(i64, bool)> {
        let i = self.selected_event()?;
        let call = if self.events.get(i).is_some_and(is_result) && i > 0 { i - 1 } else { i };
        self.result_of(call)
    }

    /// The raw source line for the inspected event, unformatted.
    fn raw_source_line(&self) -> Option<String> {
        if self.follow_return {
            return self.raw_source.clone();
        }
        let line = self.events.get(self.selected_event()?)?.line;
        self.raw_at(line)
    }

    /// Raw source line for event `line` (inspector read, else a synthetic line).
    fn raw_at(&self, line: i64) -> Option<String> {
        if self.session.as_ref().is_some_and(|s| s.host.is_some()) {
            return self.raw_source.clone();
        }
        if let (Some(index), Some(session)) = (&self.index, &self.session)
            && let Some(text) = index.raw_line(&session.id, line).ok().flatten()
        {
            return Some(text);
        }
        self.raw_lines.get(&line).cloned()
    }

    fn selected_tool_call(&self) -> Option<usize> {
        let n = *self.oshown.get(self.sel_pos())?;
        match self.outline_items.get(n)? {
            OutlineItem::Event(i) | OutlineItem::Body(i) if self.events.get(*i).is_some_and(is_call) => Some(*i),
            _ => None,
        }
    }

    /// `p`: peek a tool call while its session is active, or once the call has a result.
    fn open_peek(&mut self) -> bool {
        let Some(i) = self.selected_tool_call() else { return false };
        let active = self.session.as_ref().is_some_and(|s| s.status == Status::Active);
        if !active && self.result_of(i).is_none() {
            return false;
        }
        self.peek = self.events.get(i).map(|e| e.line);
        self.raw_scroll = 0;
        self.refresh_peek();
        self.peek.is_some()
    }

    fn close_peek(&mut self) {
        self.peek = None;
        self.raw = None;
        self.raw_scroll = 0;
    }

    fn refresh_peek(&mut self) -> bool {
        let text = self.peek_text();
        let changed = self.raw.as_deref() != Some(text.as_str());
        self.raw = Some(text);
        changed
    }

    /// Tail of the call's output. A finished call reads its result line; a running one, its own.
    fn peek_text(&self) -> String {
        let Some(line) = self.peek else { return "no output yet".into() };
        let call = self.events.iter().position(|e| e.line == line && is_call(e));
        let src = call.and_then(|i| self.result_of(i).map(|(l, _)| l).or(Some(line))).and_then(|l| self.raw_at(l));
        src.as_deref().and_then(peek_output).filter(|t| !t.is_empty()).map(|t| tail_lines(&t, PEEK_TAIL)).unwrap_or_else(|| "no output yet".into())
    }

    /// `r`: resume the session where it can run. claude, codex and grok sessions on this machine resume in grok;
    /// another harness's own resume opens in a new Rex tab; a session on another machine resumes there, over ssh
    /// in a new Rex tab. Outside Rex the command is copied instead. Anything that starts a harness raises a warning
    /// first; a running session is never resumed (a second writer).
    fn resume(&mut self, row: Option<SessionRow>) -> InputOutcome {
        let Some(row) = row else { return InputOutcome::Unchanged };
        if row.status == Status::Active || self.running(&row) {
            // Its harness is still running the session: a resume would be a second writer.
            self.set_status("running now: resuming would start a second writer · J jumps to it");
            return InputOutcome::Changed;
        }
        let how = match self.resume_how(&row) {
            Ok(how) => how,
            Err(why) => return InputOutcome::Action(Action::TracesNotice { text: why }),
        };
        if let Resume::Copy(text) = how {
            self.copy_note = Some(text.clone());
            return InputOutcome::Action(Action::TracesCopy { text });
        }
        let name = clean_name(&row);
        let ask = match &how {
            Resume::Grok(_) => format!("Resume \"{name}\" in grok? It can start a model turn."),
            Resume::Tab(_) if row.host.is_some() => format!("Resume \"{name}\" on {} over ssh, in a new Rex tab?", row.host.as_deref().unwrap_or_default()),
            _ => format!("Resume \"{name}\" in {}, in a new Rex tab?", source_label(&row.source)),
        };
        self.warn(control::Confirm::Resume(row, how), 'r', ask, "resume")
    }

    /// A confirmed resume.
    pub(super) fn do_resume(&mut self, row: &SessionRow, how: Resume) -> InputOutcome {
        match how {
            Resume::Grok(t) => InputOutcome::Action(Action::TracesResume { source: t.source, native_id: t.native_id }),
            Resume::Tab(cmd) => self.run_cmds(vec![cmd], format!("resumed {} in a new Rex tab", clean_name(row))),
            Resume::Copy(text) => {
                self.copy_note = Some(text.clone());
                InputOutcome::Action(Action::TracesCopy { text })
            }
        }
    }

    /// How `r` resumes `row`, or why it cannot.
    fn resume_how(&self, row: &SessionRow) -> Result<Resume, String> {
        let none = || format!("no resume command for {}", row.source);
        if row.host.is_none()
            && let Some(t) = resume_target(row)
        {
            return Ok(Resume::Grok(t));
        }
        let cmd = resume_command(row).ok_or_else(none)?;
        let label: String = format!("resume {}", clean_name(row)).chars().take(28).collect();
        let argv: Vec<String> = match &row.host {
            None => {
                let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
                vec![shell, "-lc".into(), cmd.clone()]
            }
            Some(host) => {
                let target = self.target_for(row).ok_or_else(|| format!("no ssh target for {host}"))?;
                let quoted = shlex::try_quote(&cmd).map(|q| q.into_owned()).map_err(|_| none())?;
                vec!["ssh".into(), "-t".into(), target, format!("exec \"$SHELL\" -l -c {quoted}")]
            }
        };
        let Some(session) = &self.rex else {
            let line = argv.iter().map(|a| shlex::try_quote(a).map(|q| q.into_owned()).unwrap_or_else(|_| a.clone())).collect::<Vec<_>>();
            return Ok(Resume::Copy(if row.host.is_some() { line.join(" ") } else { cmd }));
        };
        let mut tab = vec!["rex".to_string(), "window".into(), "new".into(), "-s".into(), session.clone(), label, "--".into()];
        tab.extend(argv);
        Ok(Resume::Tab(tab))
    }

    /// `y` in the session list (no board): the session's details.
    fn copy_session(&mut self, row: Option<SessionRow>) -> InputOutcome {
        let Some(row) = row else { return InputOutcome::Unchanged };
        let state = match self.board.as_ref() {
            Some(b) => b.state_of(&row),
            None if row.failed => board::RowState::Err,
            None if row.status == Status::Active => board::RowState::Run,
            None => board::RowState::Done,
        };
        let text = board::session_text(&row, state, &self.local_host);
        self.copy_note = Some(format!("{}'s details", clean_name(&row)));
        InputOutcome::Action(Action::TracesCopy { text })
    }

    // ---- remote hosts: every ssh call runs on its own thread; the 1s poll collects results ----

    fn target_for(&self, row: &SessionRow) -> Option<String> {
        self.hosts.iter().find(|t| Some(remote::label(t)) == row.host.as_deref()).cloned()
    }

    /// Collect finished fetches and start the next round when due. True when something changed.
    fn poll_remote(&mut self) -> bool {
        let mut redraw = false;
        let mut done = Vec::new();
        if let Some(rx) = &self.remote_rx {
            loop {
                match rx.try_recv() {
                    Ok(h) => done.push(h),
                    Err(mpsc::TryRecvError::Empty) => break,
                    // Every host thread has exited; one that panicked never answered, so stop waiting for it.
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.remote_pending = 0;
                        break;
                    }
                }
            }
        }
        for h in done {
            self.remote_pending = self.remote_pending.saturating_sub(1);
            self.apply_host(h);
            redraw = true;
        }
        if self.remote_pending == 0 {
            self.remote_rx = None;
            if !(self.mode == Mode::Live || self.live_return || self.hosts.is_empty()) && self.remote_at.is_none_or(|t| t.elapsed() >= REMOTE_EVERY) {
                self.remote_at = Some(Instant::now());
                let (tx, rx) = mpsc::channel();
                self.remote_rx = Some(rx);
                self.remote_pending = self.hosts.len();
                for target in self.hosts.clone() {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        let result = remote::fetch_sessions(&target, &RemoteFilter { limit: 200, ..Default::default() });
                        let _ = tx.send(HostResult { target, result });
                    });
                }
            }
        }
        if let Some(rx) = &self.remote_ev
            && let Ok(ev) = rx.try_recv()
        {
            self.remote_ev = None;
            if self.mode != Mode::List && self.session.as_ref().is_some_and(|s| s.id == ev.session_id) {
                self.remote_loading = false;
                match ev.result {
                    Ok(rows) => {
                        self.remote_noise = ev.noise;
                        self.tools = tool_names(&rows);
                        self.remote_all = rows;
                        self.filter_remote();
                    }
                    Err(e) => self.set_status(e.to_string()),
                }
                redraw = true;
            }
        }
        while let Ok(m) = self.body_rx.try_recv() {
            if self.session.as_ref().is_some_and(|s| s.id == m.session_id) {
                self.settle_body(m.line, m.text);
                redraw = true;
            }
        }
        if let Some(rx) = &self.raw_rx
            && let Ok((text, body)) = rx.try_recv()
        {
            self.raw_rx = None;
            self.raw_source = Some(text.clone());
            self.raw = Some(pretty(Ok(Some(text))));
            self.payload.body = Some(body);
            redraw = true;
        }
        redraw
    }

    /// Merge one host's answer; on failure keep showing its last good rows and say so.
    fn apply_host(&mut self, h: HostResult) {
        let keep = self.selected_key();
        match h.result {
            Ok(Fetched { rows, note }) => {
                self.remote_err.remove(&h.target);
                self.remote_rows.insert(h.target, rows);
                if let Some(note) = note {
                    self.set_status(note);
                }
            }
            Err(e) => {
                let mut msg = e.to_string();
                if let Some((age, rows)) = remote::cached_sessions(&h.target) {
                    msg.push_str(&format!(" · cached {}s ago", age.as_secs()));
                    self.remote_rows.insert(h.target.clone(), rows);
                }
                self.remote_err.insert(h.target, msg);
            }
        }
        self.rebuild_ledger();
        self.keep_selection(keep);
    }

    /// Fetch the open remote session's events, or refilter the ones we have.
    fn load_remote_events(&mut self) {
        if !self.remote_all.is_empty() && self.remote_noise == self.include_noise {
            return self.filter_remote();
        }
        let Some(session) = self.session.clone() else { return };
        let Some(target) = self.target_for(&session) else {
            self.set_status("host is no longer configured");
            return;
        };
        self.remote_loading = true;
        self.install_trajectory(Vec::new(), None, Vec::new());
        let (tx, rx) = mpsc::channel();
        self.remote_ev = Some(rx);
        let noise = self.include_noise;
        std::thread::spawn(move || {
            let result = remote::fetch_events(&target, remote::remote_id(&target, &session.id), &EventQuery { include_noise: noise, limit: EVENT_PAGE });
            let _ = tx.send(RemoteEvents { session_id: session.id, noise, result });
        });
    }

    /// Remote events carry no server-side filters; apply the trajectory filters here.
    fn filter_remote(&mut self) {
        let q = self.event_query.to_lowercase();
        let tool = self.tool_filter.and_then(|i| self.tools.get(i)).cloned();
        let rows: Vec<EventRow> = self
            .remote_all
            .iter()
            .filter(|e| !self.event_errors_only || e.is_error)
            .filter(|e| tool.as_deref().is_none_or(|t| e.kind == "tool" && e.title == t))
            .filter(|e| {
                q.is_empty() || [Some(&e.title), Some(&e.preview), e.detail.as_ref(), e.intent.as_ref()].into_iter().flatten().any(|f| f.to_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        let kids = self.session.as_ref().and_then(|s| self.shown_children.get(&s.id).cloned()).unwrap_or_default();
        self.install_trajectory(rows, None, kids);
    }

    fn open_remote_inspector(&mut self) {
        let Some(line) = self.selected_event().and_then(|i| self.events.get(i)).map(|e| e.line) else { return };
        let Some(session) = self.session.clone() else { return };
        let Some(target) = self.target_for(&session) else { return };
        let (tx, rx) = mpsc::channel();
        self.raw_rx = Some(rx);
        self.raw_source = None;
        self.raw = Some("fetching from the remote host…".into());
        let (call, shape) = self.payload_target().unwrap_or((line, Shape::Prose));
        let result = self.payload_result();
        self.payload.open(None, shape);
        self.raw_scroll = 0;
        self.mode = Mode::Inspector;
        std::thread::spawn(move || {
            let fetch = |l: i64| remote::fetch_raw(&target, remote::remote_id(&target, &session.id), l).map_err(|e| e.to_string());
            let raw = fetch(line);
            let own = if call == line { raw.clone() } else { fetch(call) };
            let body = compose_body(own, result.map(|(l, error)| (fetch(l), error)));
            let text = match raw {
                Ok(Some(text)) => text,
                Ok(None) => String::new(),
                Err(e) => format!("{{\"error\": \"{e}\"}}"),
            };
            let _ = tx.send((text, body));
        });
    }
}

// ---------------------------------------------------------------- live screen

const HOUR_MS: i64 = 3_600_000;
const HINTS: &str = " enter open   j/k   h/l fold   / search   q quit";
const INSTALL_LINE: &str =
    " install hooks: crates/codegen/xai-grok-traces/hooks/install.sh --apply";

/// The last answer from one remote host: rows as fetched, when, and whether the latest fetch succeeded.
struct RemoteLive {
    rows: Vec<LiveRow>,
    fetched_at: Instant,
    ok: bool,
    note: Option<String>,
    /// The last answer was an empty one with a note (schema gate): stale rows from before must not come back.
    gated: bool,
}

struct LiveHostResult {
    target: String,
    result: Result<Fetched<LiveRow>, remote::Error>,
}

/// A finished local fold; `generation` lets a stale one be dropped.
struct LiveFold {
    generation: u64,
    /// When the fold was requested: the instant its ages are measured at.
    at: Instant,
    rows: Result<Vec<LiveRow>, String>,
    /// Titles of parents that are not among the rows (for `↑ <parent>`).
    titles: HashMap<String, String>,
    /// Hook receipts in the last hour, for the empty state.
    receipts_hour: i64,
    /// Whether any receipt exists; asked only while the state does not know yet.
    receipts_any: Option<bool>,
}

struct FoldReq {
    now_ms: i64,
    at: Instant,
    generation: u64,
    need_total: bool,
}

/// Wraps `text` to `width` columns (one entry per screen line), capped at `BODY_LINES` plus a tail line.
fn wrap_body(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.replace('\t', "    ");
        let body = line.trim_start();
        if body.is_empty() {
            out.push(String::new());
        } else {
            let indent = line.get(..line.len() - body.len()).unwrap_or("");
            let indent_w = cols(indent);
            // An indent that leaves no room for text is dropped for this line.
            let (indent, avail) = if indent_w < width {
                (indent, width - indent_w)
            } else {
                ("", width)
            };
            out.extend(
                modal_window::word_wrap(body, avail)
                    .into_iter()
                    .map(|row| format!("{indent}{row}")),
            );
        }
        if out.len() > BODY_LINES {
            break;
        }
    }
    if out.len() > BODY_LINES {
        out.truncate(BODY_LINES);
        out.push("… Enter for inspector".to_string());
    }
    out
}

/// Display columns of `s`, measured per char as the body wrap always has.
fn cols(s: &str) -> usize {
    s.chars()
        .map(|c| UnicodeWidthChar::width(c).unwrap_or(0))
        .sum()
}

/// Scrolls so row `sel` sits fully inside `height` lines. Row `i` is `heights[i]` lines tall, and
/// `gaps[i]` is the blank lines before (`pre`) and after (`post`) it. The gap before a row and the
/// gap after the row above it count as one line. The pre-spacer of the first drawn row is left out:
/// nothing is painted above the first line on screen, and every later pre-spacer is counted, so the
/// selected row keeps the spacer above it when the rows above still fit.
fn fit_rows(sel: usize, scroll: &mut usize, heights: &[usize], gaps: &[(u16, u16)], height: usize) {
    if sel < *scroll {
        *scroll = sel;
    }
    while *scroll < sel && row_span(*scroll, sel, heights, gaps) > height {
        *scroll += 1;
    }
}

/// Scroll for the next paint. While the selection is the row painted last time, its header keeps
/// its screen line (folds and arriving bodies change heights around it); otherwise the selection
/// is brought on screen.
fn place_scroll(state: &mut TracesModalState, heights: &[usize], gaps: &[(u16, u16)], height: usize) {
    let sel = state.sel_pos();
    let key = state.oshown.get(sel).and_then(|&n| state.key_at(n));
    let anchored = state.anchor.as_ref().filter(|(k, _)| Some(k) == key).map(|&(_, y)| y);
    match anchored {
        Some(y) => state.event_scroll = anchor_scroll(y, sel, heights, gaps, height),
        None => fit_rows(sel, &mut state.event_scroll, heights, gaps, height),
    }
}

/// The first row to draw so row `sel`'s header lands on screen line `y` (clamped into `height`), or
/// as close above it as the rows allow. A block taller than the viewport keeps its header at `y`.
fn anchor_scroll(y: usize, sel: usize, heights: &[usize], gaps: &[(u16, u16)], height: usize) -> usize {
    let y = y.min(height.saturating_sub(1));
    let (mut scroll, mut top) = (sel, 0);
    while scroll > 0 {
        let above = heights.get(scroll - 1).copied().unwrap_or(0) + gap_before(gaps, scroll);
        if top + above > y {
            break;
        }
        top += above;
        scroll -= 1;
    }
    scroll
}

/// Screen lines from shown row `from` through `to`, both inclusive.
fn row_span(from: usize, to: usize, heights: &[usize], gaps: &[(u16, u16)]) -> usize {
    if from > to {
        return 0;
    }
    let mut total = heights.get(from).copied().unwrap_or(0);
    for i in from + 1..=to {
        total += gap_before(gaps, i) + heights.get(i).copied().unwrap_or(0);
    }
    total
}

/// The one blank line before shown row `i`: its pre-spacer, or the post-spacer of the row above.
fn gap_before(gaps: &[(u16, u16)], i: usize) -> usize {
    let pre = gaps.get(i).map(|g| g.0).unwrap_or(0);
    let post = i.checked_sub(1).and_then(|p| gaps.get(p)).map(|g| g.1).unwrap_or(0);
    usize::from(pre.max(post))
}

/// Blank lines before and after each shown row. A block is a depth-0 outline row plus the visible
/// rows under it. A block taller than one line gets one spacer above and one below, except the first
/// row of the list (nothing above the first drawn line) and the single shared spacer between two tall
/// blocks. A list shorter than 8 lines gets none: the rows stay dense.
fn row_gaps(state: &TracesModalState, heights: &[usize], list_height: usize) -> Vec<(u16, u16)> {
    let n = state.oshown.len();
    let mut gaps = vec![(0u16, 0u16); n];
    if list_height < 8 || n == 0 {
        return gaps;
    }
    let depth = |i: usize| {
        state
            .oshown
            .get(i)
            .and_then(|&node| state.outline.nodes.get(node))
            .map_or(0, |node| node.depth)
    };
    let mut i = 0;
    let mut prev_tall = false;
    while i < n {
        let start = i;
        let mut lines = heights.get(i).copied().unwrap_or(1);
        i += 1;
        while i < n && depth(i) > 0 {
            lines += heights.get(i).copied().unwrap_or(1);
            i += 1;
        }
        if lines <= 1 {
            prev_tall = false;
            continue;
        }
        if start > 0 && !prev_tall {
            if let Some(gap) = gaps.get_mut(start) {
                gap.0 = 1;
            }
        }
        if let Some(gap) = gaps.get_mut(i.saturating_sub(1)) {
            gap.1 = 1;
        }
        prev_tall = true;
    }
    gaps
}

/// Output strings in one raw line (`output`/`stdout`/`stderr`/`result`, and `content`/`text` inside a
/// tool result). `None` when the line has no output yet. A non-JSON line is itself the output.
fn peek_output(raw: &str) -> Option<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (!raw.trim().is_empty()).then(|| raw.trim().to_string());
    };
    fn out_key(k: &str) -> bool {
        matches!(k, "output" | "result" | "stdout" | "stderr" | "partial_output")
    }
    fn resultish(t: &str) -> bool {
        matches!(t, "tool_result" | "toolResult" | "tool-result" | "function_call_output")
    }
    fn walk(v: &serde_json::Value, res: bool, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Array(xs) => xs.iter().for_each(|x| walk(x, res, out)),
            serde_json::Value::Object(m) => {
                let res = res || m.get("type").and_then(|t| t.as_str()).is_some_and(resultish) || m.get("role").and_then(|r| r.as_str()) == Some("tool_result");
                for (k, x) in m {
                    if matches!(k.as_str(), "input" | "arguments" | "args" | "params") {
                        continue;
                    }
                    if let serde_json::Value::String(s) = x && (out_key(k) || (res && matches!(k.as_str(), "content" | "text"))) {
                        push_chunk(out, s);
                    } else {
                        walk(x, res, out);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(&v, false, &mut out);
    (!out.is_empty()).then(|| out.join("\n"))
}

fn tail_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// The human text of one raw trajectory line: message text, thinking, tool inputs and tool output, in
/// order, found by key across Claude, Codex and Pi shapes. Falls back to `pretty()` when none is found.
fn body_text(raw: &str) -> String {
    body_text_joined(raw, "\n\n")
}

/// `body_text` with its chunks joined by `join`: a blank line between an event's blocks, a single newline
/// inside a result.
fn body_text_joined(raw: &str, join: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) {
        collect_text(&v, &mut out);
    }
    if out.is_empty() {
        return pretty(Ok(Some(raw.to_string())));
    }
    out.join(join)
}

fn collect_text(v: &serde_json::Value, out: &mut Vec<String>) {
    use serde_json::Value;
    match v {
        Value::Array(items) => items.iter().for_each(|x| collect_text(x, out)),
        Value::Object(map) => {
            for (key, x) in map {
                let key = key.as_str();
                match x {
                    Value::String(s) if TEXT_KEYS.contains(&key) || key == "content" || key == "message" => push_chunk(out, s),
                    Value::String(s) if INPUT_KEYS.contains(&key) => push_chunk(out, s),
                    _ if INPUT_KEYS.contains(&key) => collect_text(x, out),
                    _ => collect_text(x, out),
                }
            }
        }
        _ => {}
    }
}

/// Appends a non-blank chunk, skipping it when it repeats the one before.
fn push_chunk(out: &mut Vec<String>, s: &str) {
    let t = s.trim_end();
    if t.trim().is_empty() || out.last().is_some_and(|last| last.as_str() == t) {
        return;
    }
    out.push(t.to_string());
}

/// Body text of one raw line; a line that is gone reads as a placeholder, a failed read as its error.
fn body_of(raw: Result<Option<String>, String>, join: &str) -> Result<String, String> {
    match raw {
        Ok(Some(line)) if !line.is_empty() => Ok(body_text_joined(&line, join)),
        Ok(_) => Ok(pretty(Ok(None))),
        Err(e) => Err(e),
    }
}

/// A body row: the event's own text, then its folded result under a separator (`✗` when it failed).
/// Any read that failed fails the whole body, so nothing half-read gets cached.
pub(super) fn compose_body(own: Result<Option<String>, String>, result: Option<(Result<Option<String>, String>, bool)>) -> Result<String, String> {
    let text = body_of(own, "\n\n")?;
    match result {
        Some((raw, error)) => {
            let sep = if error { RESULT_ERR_SEP } else { RESULT_SEP };
            Ok(format!("{text}\n{sep}\n{}", body_of(raw, "\n")?))
        }
        None => Ok(text),
    }
}

/// Distinct tool names in an event list, most used first.
fn tool_names(rows: &[EventRow]) -> Vec<String> {
    let mut n: HashMap<&str, usize> = HashMap::new();
    for e in rows.iter().filter(|e| e.kind == "tool") {
        *n.entry(e.title.as_str()).or_default() += 1;
    }
    let mut v: Vec<_> = n.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    v.into_iter().map(|(t, _)| t.to_string()).collect()
}

fn sort_rows(rows: &mut [SessionRow], sort: Sort) {
    match sort {
        Sort::Updated => rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id))),
        Sort::Started => rows.sort_by(|a, b| b.started_at.cmp(&a.started_at).then_with(|| a.id.cmp(&b.id))),
        Sort::Events => rows.sort_by(|a, b| b.event_count.cmp(&a.event_count).then_with(|| a.id.cmp(&b.id))),
        Sort::Duration => rows.sort_by(|a, b| b.duration_ms.cmp(&a.duration_ms).then_with(|| a.id.cmp(&b.id))),
        Sort::Errors => rows.sort_by(|a, b| b.error_count.cmp(&a.error_count).then_with(|| a.id.cmp(&b.id))),
    }
}

type Ledger = (Vec<SessionRow>, HashMap<String, Vec<SessionRow>>);
type Trajectory = (Vec<EventRow>, Option<SessionRow>, Vec<SessionRow>);

/// Roots (running ones first when sorted by update) and, when browsing, each root's children.
fn query_ledger(index: &TraceIndex, filter: &SessionFilter, browse: bool) -> Result<Ledger, xai_grok_traces::Error> {
    let mut sessions = index.list_sessions(filter)?;
    let mut children: HashMap<String, Vec<SessionRow>> = HashMap::new();
    if browse {
        // Children of children too, down to MAX_DEPTH; a parent already fetched is skipped, so cycles end.
        let mut open: Vec<(String, usize)> = sessions.iter().filter(|r| r.children > 0).map(|r| (r.id.clone(), 0)).collect();
        while let Some((id, depth)) = open.pop() {
            if depth >= MAX_DEPTH || children.contains_key(&id) {
                continue;
            }
            let Ok(kids) = index.children(&id) else { continue };
            open.extend(kids.iter().filter(|k| k.children > 0).map(|k| (k.id.clone(), depth + 1)));
            children.insert(id, kids);
        }
        if filter.sort == Sort::Updated {
            // A finished parent with a running child counts as running.
            let running: HashMap<String, bool> = sessions
                .iter()
                .map(|r| (r.id.clone(), r.status == Status::Active || children.get(&r.id).is_some_and(|k| k.iter().any(|c| c.status == Status::Active))))
                .collect();
            sessions.sort_by_key(|r| !running[&r.id]);
        }
    }
    Ok((sessions, children))
}

fn query_trajectory(index: &TraceIndex, id: &str, filter: &EventFilter) -> Result<Trajectory, xai_grok_traces::Error> {
    let rows = index.list_events(id, filter)?;
    let session = index.session(id).ok().flatten();
    let mut children = match &session {
        Some(s) if s.children > 0 => index.children(&s.id).unwrap_or_default(),
        _ => Vec::new(),
    };
    children.sort_by_key(|c| c.started_at);
    Ok((rows, session, children))
}

struct Request {
    generation: u64,
    sessions: SessionFilter,
    browse: bool,
    /// The open trajectory (session id, event count we have).
    open: Option<(String, i64)>,
    events: EventFilter,
}

struct Snapshot {
    generation: u64,
    ledger: Result<Ledger, xai_grok_traces::Error>,
    trajectory: Option<Loaded>,
}

struct Loaded {
    session_id: String,
    rows: Vec<EventRow>,
    session: Option<SessionRow>,
    children: Vec<SessionRow>,
}

fn run_request(index: &TraceIndex, req: Request) -> Snapshot {
    let trajectory = req.open.and_then(|(id, count)| {
        // Only requery the trajectory when the session grew.
        let grown = index.session(&id).ok().flatten().is_some_and(|s| s.event_count != count);
        if !grown {
            return None;
        }
        let (rows, session, children) = query_trajectory(index, &id, &req.events).ok()?;
        Some(Loaded { session_id: id, rows, session, children })
    });
    Snapshot { generation: req.generation, ledger: query_ledger(index, &req.sessions, req.browse), trajectory }
}

fn is_result(e: &EventRow) -> bool {
    e.role.as_deref() == Some("tool_result")
}

fn is_call(e: &EventRow) -> bool {
    e.kind == "tool" && e.role.as_deref() == Some("tool")
}

/// An Agent/Task tool call: a subagent dispatch.
fn is_dispatch(e: &EventRow) -> bool {
    is_call(e) && matches!(e.title.to_ascii_lowercase().as_str(), "agent" | "task")
}

pub(super) fn norm(s: &str) -> String {
    one_line(s).to_lowercase()
}

fn move_sel(sel: &mut usize, len: usize, delta: isize) {
    if len == 0 {
        *sel = 0;
        return;
    }
    *sel = (*sel as isize + delta).clamp(0, len as isize - 1) as usize;
}

/// Returns true when the key was consumed by the line editor.
fn edit_line(text: &mut String, key: &KeyEvent) -> bool {
    match key.code {
        KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            text.push(c);
            true
        }
        KeyCode::Backspace => {
            text.pop();
            true
        }
        _ => false,
    }
}

/// Viewport recorded while drawing the ledger or the trajectory, so a later click can be mapped.
#[derive(Clone, Copy)]
struct HitList {
    rect: Rect,
    mode: Mode,
}

/// A shown row under a screen cell: `index` into the visible list, `top` the row's first line
/// (the line that draws the fold glyph).
struct RowHit {
    index: usize,
    top: u16,
}

/// Shown-row index at screen row `y`. Walks `heights` and `gaps` from `scroll` the same way
/// `render_trajectory` does: the first drawn row's pre-spacer is not painted, a height of 0 draws
/// nothing, and a click on a spacer hits nothing.
fn row_at_y(y: u16, list_y: u16, bottom: u16, scroll: usize, heights: &[usize], gaps: &[(u16, u16)]) -> Option<RowHit> {
    if list_y >= bottom || y < list_y || y >= bottom {
        return None;
    }
    let mut cy = list_y;
    for k in scroll..heights.len() {
        let h = heights.get(k).copied().unwrap_or(1) as u16;
        let (pre, post) = gaps.get(k).copied().unwrap_or((0, 0));
        if cy > list_y {
            for _ in 0..pre {
                if cy >= bottom || cy == y {
                    return None;
                }
                cy += 1;
            }
        }
        if cy >= bottom {
            return None;
        }
        if h == 0 {
            for _ in 0..post {
                if cy >= bottom || cy == y {
                    return None;
                }
                cy += 1;
            }
            continue;
        }
        let span = h.min(bottom.saturating_sub(cy));
        if (cy..cy + span).contains(&y) {
            return Some(RowHit { index: k, top: cy });
        }
        cy = cy.saturating_add(h);
        for _ in 0..post {
            if cy >= bottom || cy == y {
                return None;
            }
            cy += 1;
        }
    }
    None
}

/// Column of a ledger row's fold glyph. The name cell follows the glyph, source, and (when shown) host.
fn ledger_fold_col(list_x: u16, host: bool, guides: &[bool]) -> u16 {
    let name_x = list_x + if host { 19 } else { 10 };
    name_x + guide_prefix(guides).width() as u16
}

impl TracesModalState {
    fn list_rect(&self) -> Option<Rect> {
        self.hit_list.filter(|h| h.mode == self.mode).map(|h| h.rect)
    }

    fn hit_heights(&self) -> Vec<usize> {
        if self.mode == Mode::List {
            return vec![1; self.ledger.len()];
        }
        if self.row_h.len() == self.oshown.len() { self.row_h.clone() } else { vec![1; self.oshown.len()] }
    }

    fn row_hit(&self, y: u16, list: Rect) -> Option<RowHit> {
        let heights = self.hit_heights();
        let gaps = if self.mode == Mode::Trajectory { row_gaps(self, &heights, list.height as usize) } else { Vec::new() };
        let scroll = if self.mode == Mode::List { self.scroll } else { self.event_scroll };
        row_at_y(y, list.y, list.y.saturating_add(list.height), scroll, &heights, &gaps)
    }

    /// The click is on this row's fold glyph, on the row's first line, and the glyph was drawn.
    fn on_fold(&self, column: u16, row: u16, hit: &RowHit, list: Rect) -> bool {
        if row != hit.top {
            return false;
        }
        match self.mode {
            Mode::List => {
                let Some(&n) = self.ledger.get(hit.index) else { return false };
                if !self.tree.has_children(n) {
                    return false;
                }
                let host = !self.hosts.is_empty();
                let guides = self.nodes.get(n).map(|node| node.guides.as_slice()).unwrap_or(&[]);
                let fold_x = ledger_fold_col(list.x, host, guides);
                let name_w = ledger_cols(list.width as usize, host).name as u16;
                let name_x = list.x + if host { 19 } else { 10 };
                column == fold_x && fold_x < name_x.saturating_add(name_w)
            }
            Mode::Trajectory => {
                let Some(&n) = self.oshown.get(hit.index) else { return false };
                if !self.outline.has_children(n) {
                    return false;
                }
                let depth = self.outline.nodes.get(n).map_or(0, |node| node.depth);
                let fold_x = list.x + TEXT_COL as u16 + (depth as u16) * MARK_W as u16;
                column == fold_x && fold_x < list.x.saturating_add(list.width)
            }
            Mode::Inspector | Mode::Live | Mode::Follow => false,
        }
    }

    fn select_at(&mut self, pos: usize) {
        match self.mode {
            Mode::List => self.selected = pos,
            Mode::Trajectory => self.goto(pos),
            Mode::Inspector | Mode::Live | Mode::Follow => {}
        }
    }

    fn reveal_selection(&mut self) {
        match self.mode {
            Mode::List => {
                let height = self.list_rect().map_or(0, |r| r.height as usize);
                keep_visible(self.selected, &mut self.scroll, height);
            }
            Mode::Trajectory => {
                let Some(list) = self.list_rect() else { return };
                let heights = self.hit_heights();
                let gaps = row_gaps(self, &heights, list.height as usize);
                fit_rows(self.sel_pos(), &mut self.event_scroll, &heights, &gaps, list.height as usize);
            }
            Mode::Inspector | Mode::Live | Mode::Follow => {}
        }
    }

    fn wheel(&mut self, delta: isize) -> InputOutcome {
        match self.mode {
            Mode::List => {
                let before = (self.selected, self.scroll);
                move_sel(&mut self.selected, self.ledger.len(), delta);
                self.reveal_selection();
                if before == (self.selected, self.scroll) { InputOutcome::Unchanged } else { InputOutcome::Changed }
            }
            Mode::Trajectory => {
                let before = (self.sel_pos(), self.event_scroll);
                self.step(delta);
                self.reveal_selection();
                if before == (self.sel_pos(), self.event_scroll) { InputOutcome::Unchanged } else { InputOutcome::Changed }
            }
            Mode::Inspector | Mode::Live => InputOutcome::Unchanged,
            Mode::Follow => {
                let moved = self.follow_view.as_mut().is_some_and(|f| f.step(delta));
                if moved { InputOutcome::Changed } else { InputOutcome::Unchanged }
            }
        }
    }

    fn click(&mut self, column: u16, row: u16) -> InputOutcome {
        let Some(list) = self.list_rect() else { return InputOutcome::Unchanged };
        if column < list.x || column >= list.x.saturating_add(list.width) {
            return InputOutcome::Unchanged;
        }
        let Some(hit) = self.row_hit(row, list) else { return InputOutcome::Unchanged };
        // Fold wins over Enter. A second click on the selected row is Enter (a double-click lands here too).
        if self.on_fold(column, row, &hit, list) {
            self.select_at(hit.index);
            return handle_traces_key(self, &KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        }
        let already = match self.mode {
            Mode::List => hit.index == self.selected,
            Mode::Trajectory => hit.index == self.sel_pos(),
            Mode::Inspector | Mode::Live | Mode::Follow => false,
        };
        if already {
            return handle_traces_key(self, &KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        }
        self.select_at(hit.index);
        InputOutcome::Changed
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod live_tests;

/// Rows grok's view gives its "Also live" strip in a screen `height` tall with `others` running elsewhere: a header
/// and up to five agents, one line when short, none when the stream would get too few.
pub(crate) fn live_strip_rows(height: u16, others: usize) -> u16 {
    deck::bands(height, others).1
}

/// Draw grok's view's "Also live" strip in `area`: the follow deck's strip.
pub(crate) fn render_live_strip(buf: &mut Buffer, area: Rect, others: &[SessionRow], waiting: &HashSet<String>, theme: &Theme) {
    deck::render_strip(buf, area, None, others, waiting, theme);
}
