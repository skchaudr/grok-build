//! `grok traces`: the pager starts straight into the traces modal with no agent session behind it.
//! The mode is process-wide and set once by the CLI, so a static is enough.

use std::io;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use agent_client_protocol as acp;
use xai_acp_lib::AcpClientMessage;
use xai_grok_shell::extensions::notification::SessionNotification;
use xai_grok_shell::session::storage::{
    ReplayEmission, ReplayLookupFallback, ReplayPathHint, ReplayedUpdate, stream_replay_updates_at_hinted,
};

use crate::acp::claude_feed::{self, Event, Fed};
use crate::acp::live_feed::{self, Job, TraceLive};
use crate::acp::pi_feed;
use crate::acp::codex_feed;
use crate::acp::tracker::AcpUpdateTracker;
use crate::app::actions::{Action, Effect};
use crate::app::agent::{AgentId, AgentSession, AgentState};
use crate::app::agent_view::AgentView;
use crate::app::app_view::{ActiveView, AppView, AuthState, TrustState};
use crate::scrollback::state::ScrollbackState;
use crate::app::consent::ConsentState;
use crate::views::modal::ActiveModal;

static STANDALONE: AtomicBool = AtomicBool::new(false);
/// Session id (prefix) still to open once the index can answer for it.
static PENDING: Mutex<Option<String>> = Mutex::new(None);

pub const TITLE: &str = "traces";

pub(crate) use super::traces_live::local_copy;

pub fn enable(session: Option<String>) {
    STANDALONE.store(true, Ordering::Release);
    *PENDING.lock().unwrap() = session.filter(|s| !s.trim().is_empty());
}

pub fn is_standalone() -> bool {
    STANDALONE.load(Ordering::Acquire)
}

/// Build the agent view the modal lives on without sending `session/new`, then open the modal on it.
/// Trust, consent and login gate sessions; the traces modal reads local files only, so none applies.
pub(crate) fn start(app: &mut AppView) -> Vec<Effect> {
    app.trust_state = TrustState::Done;
    app.consent_state = ConsentState::Done;
    app.auth_state = AuthState::Done;
    let (agent_id, _create_session) =
        super::session::lifecycle::dispatch_new_session_inner_with_id(app, None, false);
    if let Some(agent) = app.agents.get_mut(&agent_id) {
        agent.session_starting_since = None;
        agent.session.prompt_history_loading = false;
    }
    let effects = super::dispatch(Action::OpenTraces, app);
    open_pending(app, false);
    effects
}

/// Open the requested session once it is indexed. After the scan finished, a miss is reported instead.
pub(crate) fn open_pending(app: &mut AppView, scan_done: bool) {
    let mut pending = PENDING.lock().unwrap();
    let Some(prefix) = pending.clone() else { return };
    let Some(agent) = super::ctx::get_active_agent_mut(app) else { return };
    let Some(ActiveModal::Traces { state }) = agent.active_modal.as_mut() else { return };
    match state.open_by_prefix(&prefix) {
        Ok(()) => *pending = None,
        Err(msg) if scan_done => {
            state.status = Some(msg);
            *pending = None;
        }
        Err(_) => {}
    }
}

/// Enter on a Claude, Pi or Codex session in the sessions list: the transcript, converted, goes through the session-event handler into a
/// read-only view (no composer) as a replay; the sessions list waits in `trace_return` for Esc.
pub(crate) fn open_claude(app: &mut AppView, row: xai_grok_traces::SessionRow) {
    open_claude_in(app, row, is_standalone());
}

/// `grok traces` replays into its own view. Inside a grok session the replay gets a new agent view, so the user's session
/// is left as it was.
pub(crate) fn open_claude_in(app: &mut AppView, row: xai_grok_traces::SessionRow, standalone: bool) {
    if row.status == xai_grok_traces::Status::Active && matches!(row.source.as_str(), "claude" | "pi" | "dpi" | "codex") {
        open_live_in(app, row, standalone);
        return;
    }
    let feed = super::traces_live::local_copy(&row).and_then(|path| feed_for(&row, &path));
    open_feed_in(app, row.id.clone(), row, feed, standalone);
}

/// The session's events from its transcript at `path` (the row's own file, or a local copy of another machine's).
pub(crate) fn feed_for(row: &xai_grok_traces::SessionRow, path: &Path) -> io::Result<Vec<Fed>> {
    match row.source.as_str() {
        "pi" => pi_feed::convert(path, &row.id),
        "dpi" => pi_feed::convert_dpi(&path.to_string_lossy(), &row.id),
        "codex" => codex_feed::convert(path, &row.id),
        "grok" => grok_feed_at(path),
        "acpx" => super::hub_live::step_feed(&row.id, path),
        _ => claude_feed::convert(path, &row.id),
    }
}

/// A flow step's conversation, or a whole acpx session, from the `/acpx` modal: same read-only view, in its own agent view.
pub(crate) fn open_acpx(app: &mut AppView, request: crate::views::acpx_modal::ReplayRequest) {
    // Its own id space: a tab with the real session open must not get the replay.
    let id = match request.range {
        Some((start, end)) => format!("acpx:{}:{start}-{end}", request.session_id),
        None => format!("acpx:{}", request.session_id),
    };
    let row = xai_grok_traces::SessionRow {
        id: id.clone(),
        source: "acpx".into(),
        title: request.title,
        file_path: request.events_path,
        status: xai_grok_traces::Status::Completed,
        ..Default::default()
    };
    let feed = crate::acp::acpx_feed::convert(&row.file_path, request.range, &id);
    open_feed_in(app, id, row, feed, false);
}

/// Enter on a past grok session: same read-only view as Claude.
pub(crate) fn open_grok(app: &mut AppView, row: xai_grok_traces::SessionRow) {
    open_grok_in(app, row, is_standalone());
}

/// grok's `updates.jsonl` is already grok's events: no converter, replayed with the xAI updates kept so subagents survive.
/// The row's file is `<grok home>/sessions/<cwd>/<session id>/chat_history.jsonl`.
pub(crate) fn open_grok_in(app: &mut AppView, row: xai_grok_traces::SessionRow, standalone: bool) {
    let feed = super::traces_live::local_copy(&row).and_then(|path| grok_feed_at(&path));
    // Bound to the index's `grok:` id, not grok's own: a tab with this session open must not get the replay.
    open_feed_in(app, row.id.clone(), row, feed, standalone);
}

fn grok_feed_at(path: &Path) -> io::Result<Vec<Fed>> {
    let dir = path.parent();
    let sid = dir.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
    let home = dir
        .and_then(|d| d.ancestors().find(|a| a.file_name().is_some_and(|n| n == "sessions")))
        .and_then(Path::parent);
    // The session folder's own cwd finds `updates.jsonl` without scanning every session.
    let folder_cwd = dir.and_then(Path::parent).and_then(xai_grok_config::decode_cwd_from_dirname);
    match (&sid, home) {
        (Some(sid), Some(home)) => grok_feed(sid, home, folder_cwd.as_deref()),
        _ => Err(io::Error::other("not in a grok sessions directory")),
    }
}

fn grok_feed(sid: &str, home: &Path, cwd: Option<&str>) -> io::Result<Vec<Fed>> {
    let hint = ReplayPathHint {
        parent_cwd: cwd.map(Path::new),
        child_cwd: None,
        // The folder is known, so a miss means no `updates.jsonl`; scan only when its cwd can't be read.
        fallback: if cwd.is_some() { ReplayLookupFallback::HintedOnly } else { ReplayLookupFallback::Relocation },
    };
    let mut out = Vec::new();
    let emission = stream_replay_updates_at_hinted(sid, home, hint, |update| {
        let (event, meta) = match update {
            ReplayedUpdate::Acp(update, meta) => (Event::Acp(update), meta.unwrap_or_default()),
            ReplayedUpdate::Xai(update) => (Event::Xai(update), Default::default()),
        };
        let mut meta = meta;
        meta.insert("isReplay".into(), true.into());
        out.push(Fed { event, meta });
    })?;
    if emission == ReplayEmission::Empty {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no updates.jsonl to replay"));
    }
    Ok(out)
}

pub(super) fn open_feed_in(
    app: &mut AppView,
    session_id: String,
    row: xai_grok_traces::SessionRow,
    feed: io::Result<Vec<Fed>>,
    standalone: bool,
) {
    let ActiveView::Agent(origin) = app.active_view else { return };
    let Some(agent) = app.agents.get_mut(&origin) else { return };
    let events = match feed {
        Ok(events) => events,
        Err(e) => {
            let text = format!("can't read {}: {e}", row.file_path.display());
            match agent.active_modal.as_mut() {
                Some(ActiveModal::Traces { state }) => state.status = Some(text),
                Some(ActiveModal::Acpx { state }) => state.set_notice(text),
                Some(ActiveModal::Workbench { state }) => state.set_notice(text),
                _ => {}
            }
            return;
        }
    };
    let Some(state @ (ActiveModal::Traces { .. } | ActiveModal::Acpx { .. } | ActiveModal::Workbench { .. })) = agent.active_modal.take() else { return };
    let agent = if standalone {
        agent.clear_trace_content();
        agent
    } else {
        let id = AgentId(app.next_agent_id);
        app.next_agent_id += 1;
        let view = read_only_view(app, id);
        app.agents.insert(id, view);
        super::ctx::switch_to_agent(app, id, super::ctx::SwitchCause::Load);
        let agent = app.agents.get_mut(&id).expect("just inserted");
        agent.trace_origin = Some(origin);
        agent
    };
    agent.trace_return = Some(state);
    agent.trace_row = Some(trace_row(&row));
    // Esc back to the list needs the scrollback focused; in simple mode nothing else moves it there.
    agent.set_active_pane(crate::app::agent_view::AgentPane::Scrollback, true);
    agent.bind_session_id(acp::SessionId::new(session_id.clone()));
    if let Some(cwd) = row.cwd.as_deref() {
        agent.session.cwd = cwd.into();
        agent.session.tracker.set_session_cwd(cwd);
    }
    agent.begin_replay_window();
    agent.scrollback.begin_batch();
    let live = row.status == xai_grok_traces::Status::Active;
    let seen = live.then(|| super::traces_live::signatures(&events));
    for fed in events {
        super::super::acp_handler::handle(message(&session_id, fed), app);
    }
    let Some(agent) = super::ctx::get_active_agent_mut(app) else { return };
    agent.scrollback.end_batch();
    agent.session.loading_replay = false;
    if let Some(seen) = seen {
        // Running: its pending calls stay open, and later lines of the transcript keep arriving.
        let id = agent.session.id;
        super::traces_live::start(id, session_id, row, seen);
        return;
    }
    agent.scrollback.clear_running_clocks();
    agent.session.finish_turn(&mut agent.scrollback);
    agent.scrollback.finish_all_running();
    agent.mark_turn_finished(crate::app::cancel_latency::TurnEnd::Aborted);
}

/// A live Claude, Pi, dpi or Codex session. The row opens as running the moment a receipt or span is known.
/// Phoenix is read on the worker. A missing transcript still opens: receipts are enough.
fn open_live_in(app: &mut AppView, row: xai_grok_traces::SessionRow, standalone: bool) {
    let ActiveView::Agent(origin) = app.active_view else { return };
    let Some(agent) = app.agents.get_mut(&origin) else { return };
    let Some(state) = agent.active_modal.take().and_then(|m| match m {
        list @ (ActiveModal::Traces { .. } | ActiveModal::Acpx { .. } | ActiveModal::Workbench { .. }) => Some(list),
        other => {
            agent.active_modal = Some(other);
            None
        }
    }) else { return };
    let agent = if standalone {
        agent.clear_trace_content();
        agent
    } else {
        let id = AgentId(app.next_agent_id);
        app.next_agent_id += 1;
        let view = read_only_view(app, id);
        app.agents.insert(id, view);
        super::ctx::switch_to_agent(app, id, super::ctx::SwitchCause::Load);
        let agent = app.agents.get_mut(&id).expect("just inserted");
        agent.trace_origin = Some(origin);
        agent
    };
    agent.trace_return = Some(state);
    agent.trace_row = Some(trace_row(&row));
    agent.set_active_pane(crate::app::agent_view::AgentPane::Scrollback, true);
    agent.bind_session_id(acp::SessionId::new(row.id.clone()));
    if let Some(cwd) = row.cwd.as_deref() {
        agent.session.cwd = cwd.into();
        agent.session.tracker.set_session_cwd(cwd);
    }
    let session_id = row.id.clone();
    let remote = row.host.is_some();
    let mut subs = live_feed::SubCache::default();
    let (pieces, merger, life) = if remote {
        (Vec::new(), xai_grok_traces::merge::Merger::default(), "unknown".to_string())
    } else {
        let transcript = xai_grok_traces::live::transcript(&row.source, &row.file_path);
        let (receipts, pid_alive) = match xai_grok_traces::TraceIndex::open(&xai_grok_traces::default_db_path()) {
            Ok(idx) => {
                let receipts = idx.session_receipts(&row.id).unwrap_or_default();
                let pid_alive = row.harness_pid.map(|pid| match row.harness_start {
                    Some(start) => xai_grok_traces::live::alive(pid, start),
                    None => xai_grok_traces::live::alive_pid(pid),
                });
                (receipts, pid_alive)
            }
            Err(_) => (Vec::new(), None),
        };
        let life = xai_grok_traces::merge::session_life(&row.source, &receipts, pid_alive).to_string();
        let mut merger = xai_grok_traces::merge::Merger::default();
        merger.set_subagent_items(&subs.items(&row.file_path));
        // Spans too, so calls only Phoenix knows (a subagent's, with no receipts) land at their time instead of after all history.
        let file_name = row.file_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let spans = live_feed::fetch_spans(&row.source, &file_name, row.native_id.as_deref());
        let (pieces, _) = merger.ingest(&row.source, &transcript, &receipts, spans.as_deref().map_err(|_| ()));
        (pieces, merger, life)
    };
    let running = merger.running().map(|(id, n)| (id, n, std::time::Instant::now()));
    let events = live_feed::to_feds(&session_id, &pieces);
    agent.begin_replay_window();
    agent.scrollback.begin_batch();
    for fed in events {
        super::super::acp_handler::handle(message(&session_id, fed), app);
    }
    let Some(agent) = super::ctx::get_active_agent_mut(app) else { return };
    agent.scrollback.end_batch();
    finish_live_load(agent);
    agent.trace_live = Some(TraceLive {
        tail: live_feed::start(Job {
            source: row.source,
            session_id: session_id.clone(),
            file_path: row.file_path,
            native_id: row.native_id,
            host: row.host,
            harness_pid: row.harness_pid,
            harness_start: row.harness_start,
            merger,
            remote,
            subs,
        }),
        session_id,
        life,
        running,
        phoenix_offline: false,
    });
}

/// Apply whatever the live worker has queued. True when the status line or the scrollback changed,
/// or a call is running and its clock should tick.
pub(crate) fn drain_live(app: &mut AppView) -> bool {
    let ActiveView::Agent(_) = app.active_view else { return false };
    let Some(agent) = super::ctx::get_active_agent_mut(app) else { return false };
    let Some(live) = agent.trace_live.as_mut() else { return false };
    let clock = live.running.is_some();
    let Some(update) = live.tail.try_recv() else { return clock };
    let mut changed = false;
    if live.life != update.life {
        live.life = update.life;
        changed = true;
    }
    if live.phoenix_offline != update.phoenix_offline {
        live.phoenix_offline = update.phoenix_offline;
        changed = true;
    }
    match (&live.running, update.running) {
        (Some((have, _, _)), Some((next, _))) if *have == next => {}
        (_, Some((next, name))) => {
            live.running = Some((next, name, std::time::Instant::now()));
            changed = true;
        }
        (Some(_), None) => {
            live.running = None;
            changed = true;
        }
        (None, None) => {}
    }
    let session_id = live.session_id.clone();
    let events = update.events;
    if events.is_empty() {
        return changed || clock;
    }
    agent.scrollback.begin_batch();
    for mut fed in events {
        // As live updates: a replay after the load window is dropped, and each batch restarts its event ids at 0.
        fed.meta.remove("isReplay");
        fed.meta.remove("eventId");
        super::super::acp_handler::handle(message(&session_id, fed), app);
    }
    if let Some(agent) = super::ctx::get_active_agent_mut(app) {
        agent.scrollback.end_batch();
        settle(agent);
    }
    true
}

/// Close the load window and open at the tail, following it the way `G` does, until the user scrolls up.
pub(super) fn finish_live_load(agent: &mut AgentView) {
    agent.session.loading_replay = false;
    settle(agent);
    agent.scrollback.goto_bottom();
}

/// A thought or text block in a transcript is already whole, so nothing the feed applied stays running.
fn settle(agent: &mut AgentView) {
    agent.session.tracker.close_open_message_for_steer(&mut agent.scrollback);
}

/// Esc in the read-only view: put the sessions list back, on the session it was opened from when there is one.
pub(crate) fn leave_view(app: &mut AppView) {
    let ActiveView::Agent(id) = app.active_view else { return };
    let ask = app.traces_ask_agent;
    let Some(agent) = super::ctx::get_active_agent_mut(app) else { return };
    let Some(state) = agent.trace_return.take() else { return };
    super::traces_live::stop(id);
    if let Some(origin) = agent.trace_origin {
        // The origin may have been closed meanwhile: another session takes the list, else the welcome screen.
        let back = Some(origin)
            .filter(|o| app.agents.contains_key(o))
            .or_else(|| app.agents.keys().copied().find(|k| *k != id && Some(*k) != ask));
        match back {
            Some(back) => {
                app.agents[&back].active_modal = Some(state);
                super::ctx::switch_to_agent(app, back, super::ctx::SwitchCause::Picker);
            }
            None => super::ctx::show_welcome(app),
        }
        super::session::modal::remove_agent_and_cleanup(app, id);
        return;
    }
    let Some(agent) = super::ctx::get_active_agent_mut(app) else { return };
    agent.clear_trace_content();
    agent.side_panel.open = false;
    agent.side_panel.focused = false;
    agent.active_modal = Some(state);
}

/// `v` in a trace view: back to the list, then the session's follow deck (calls, timings, hooks, stats).
/// From a workflow hub transcript, open a deck-only modal over the transcript so `trace_return` stays parked.
pub(crate) fn open_deck(app: &mut AppView, row: xai_grok_traces::SessionRow) {
    let Some(agent) = super::ctx::get_active_agent_mut(app) else { return };
    if agent.parked_hub().is_some() {
        let index = xai_grok_traces::TraceIndex::open(&xai_grok_traces::default_db_path())
            .map_err(|e| tracing::warn!(%e, "workflow hub: traces index open failed"))
            .ok();
        let found = index.as_ref().and_then(|idx| idx.session(&row.id).ok().flatten());
        let (Some(index), Some(row)) = (index, found) else {
            if let Some(controls) = agent.trace_controls.as_deref_mut() {
                controls.set_status("no timings recorded for this agent yet");
            }
            return;
        };
        let mut state = crate::views::traces_modal::TracesModalState::open_with_hosts(Some(index), Vec::new());
        state.deck_only = true;
        state.open_follow_row(row);
        agent.active_modal = Some(ActiveModal::Traces { state: Box::new(state) });
        return;
    }
    leave_view(app);
    let Some(agent) = super::ctx::get_active_agent_mut(app) else { return };
    agent.side_panel.open = false;
    agent.side_panel.focused = false;
    if let Some(ActiveModal::Traces { state }) = agent.active_modal.as_mut() {
        state.open_follow_row(row);
    }
}

/// Tab in a trace view: back to the list, then the next running session on this machine, opened as Enter there opens it.
pub(crate) fn next_live(app: &mut AppView, back: bool) -> Vec<Effect> {
    if super::ctx::get_active_agent_mut(app).is_some_and(|a| a.parked_hub().is_some()) {
        super::hub_live::next(app, back);
        return vec![];
    }
    let Some(row) = super::ctx::get_active_agent_mut(app).and_then(|a| a.trace_next_live(back)) else { return vec![] };
    leave_view(app);
    let Some(agent) = super::ctx::get_active_agent_mut(app) else { return vec![] };
    let Some(ActiveModal::Traces { state }) = agent.active_modal.as_mut() else { return vec![] };
    match state.open_row(row) {
        crate::app::app_view::InputOutcome::Action(action) => super::dispatch(action, app),
        _ => vec![],
    }
}

/// The `grok-traces` binary beside this one when it is there (`~/.grok/bin` may not be on the Ask agent's PATH).
fn grok_traces_bin() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("grok-traces")))
        .filter(|p| p.exists())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "grok-traces".into())
}

/// What the Ask agent is told once, at the end of its first question.
pub(crate) fn ask_identity() -> String {
    let bin = grok_traces_bin();
    format!(
        "You answer questions about agent session traces. Each question names a session by its grok-traces session id. Read it with the `grok-traces` CLI ({bin}), not raw files: `grok-traces events <id> --json [--limit N] [--since-line N] [--noise]`, `grok-traces raw <id> <line>`, `grok-traces follow <id> --once --json`, `grok-traces live-json <id>`, `grok-traces list --json --roots`, `grok-traces search <query> --json`. Read only what the question needs; the session may still be growing. Quoted lines, when present, are what the question is about. Questions are unrelated unless they say otherwise. Be brief."
    )
}

/// The folder the Ask session works in.
fn ask_dir() -> std::path::PathBuf {
    if cfg!(test) {
        return std::env::temp_dir().join(format!("grok-traces-ask-test-{}", std::process::id()));
    }
    xai_grok_traces::default_db_path().parent().map(|p| p.join("ask")).unwrap_or_else(|| std::env::temp_dir().join("grok-traces-ask"))
}

/// A question as sent: the question first (the panel pins the first line), then the session and its id.
pub(crate) fn ask_message(question: &str, row: &xai_grok_traces::SessionRow) -> String {
    let mut m = format!(
        "{question}\n\nsession: {} · {}\nsession id: {}",
        xai_grok_traces::source_label(&row.source),
        crate::views::traces_modal::clean_name(row),
        row.id
    );
    if let Some(host) = &row.host {
        m.push_str(&format!("\non {host}: ssh {host} grok-traces events {} --json", xai_grok_traces::remote::remote_id(host, &row.id)));
    }
    m
}

/// The F3 panel's Ask: the question, with the viewed trace, goes to the one Ask session (created on the pager's
/// connection the first time, in its own folder), and the view stays on the trace.
pub(crate) fn ask(app: &mut AppView, question: String) -> Vec<Effect> {
    let ActiveView::Agent(view_id) = app.active_view else { return vec![] };
    let Some(view) = app.agents.get(&view_id) else { return vec![] };
    let Some(row) = view.trace_fresh_row() else { return vec![] };
    let mut message = ask_message(&question, &row);
    let mut effects = Vec::new();
    let ask_id = match app.traces_ask_agent.filter(|id| app.agents.contains_key(id)) {
        Some(id) => id,
        None => {
            let model_id = (!app.current_ui.traces_ask_model.is_empty()).then(|| acp::ModelId::new(app.current_ui.traces_ask_model.clone()));
            let folder = ask_dir();
            if let Err(e) = std::fs::create_dir_all(&folder) {
                tracing::warn!(%e, "traces ask: folder");
            }
            // Never reuse a live view's id: the new session would replace it.
            while app.agents.contains_key(&AgentId(app.next_agent_id)) {
                app.next_agent_id += 1;
            }
            let (id, created) = super::session::lifecycle::dispatch_new_session_inner_with_id(app, model_id, false);
            // The trace view has no session of its own to give up, and the Ask session works in its folder.
            effects.extend(created.into_iter().filter(|e| !matches!(e, Effect::UnregisterActiveSession { .. })).map(|mut e| {
                if let Effect::CreateSession { cwd, .. } = &mut e {
                    *cwd = folder.clone();
                }
                e
            }));
            if let Some(agent) = app.agents.get_mut(&id) {
                agent.session.cwd = folder;
            }
            app.active_view = ActiveView::Agent(view_id);
            app.traces_ask_agent = Some(id);
            message.push_str("\n\n");
            message.push_str(&ask_identity());
            id
        }
    };
    if let Some(agent) = app.agents.get_mut(&ask_id) {
        agent.session.enqueue_prompt(message);
    }
    effects.extend(super::queue::maybe_drain_queue_and_note_peek(app, ask_id));
    effects
}

/// Ctrl+N on Ask: the next question opens a new Ask session; the old one stays a dashboard row.
pub(crate) fn ask_new(app: &mut AppView) {
    app.traces_ask_agent = None;
    if let Some(agent) = super::ctx::get_active_agent_mut(app) {
        agent.side_panel.set_note("the next question starts a new Ask session".into());
    }
}

/// The row a trace view keeps, with the transcript on this machine when the row is local.
fn trace_row(row: &xai_grok_traces::SessionRow) -> (xai_grok_traces::SessionRow, Option<std::path::PathBuf>) {
    let local = row.host.is_none().then(|| row.file_path.clone());
    (row.clone(), local)
}

/// A blank top-level view for a past session; nothing is sent for it, and it has no session until the replay binds one.
fn read_only_view(app: &AppView, id: AgentId) -> AgentView {
    let mut scrollback = ScrollbackState::new();
    scrollback.set_appearance(app.appearance.clone());
    AgentView::from_app(
        app,
        AgentSession {
            id,
            acp_tx: app.acp_tx.clone(),
            session_id: None,
            models: app.models.clone(),
            state: AgentState::Idle,
            tracker: AcpUpdateTracker::new(),
            cwd: app.cwd.clone(),
            is_worktree: false,
            forked_from: None,
            pending_prompts: std::collections::VecDeque::new(),
            next_queue_id: 0,
            yolo_mode: false,
            auto_mode: false,
            prompt_history: Vec::new(),
            prompt_history_loading: false,
            loading_replay: false,
            restore_degree: None,
            rate_limited: false,
            model_incompatible: false,
            credit_limit_blocked: false,
            free_usage_blocked: false,
            available_commands: Vec::new(),
            available_commands_generation: 0,
            available_tools: None,
            model_switch_pending: false,
            hook_block_hold: false,
            blocked_prompt: None,
            user_model_preference: None,
            deferred_model_switch: None,
            bg_tasks: std::collections::BTreeMap::new(),
            bg_tool_call_to_task: std::collections::HashMap::new(),
            scheduled_tasks: std::collections::HashMap::new(),
            in_flight_prompt: None,
            forwarded_slash: None,
            turn_saw_agent_text: false,
            compact_held_prompt: None,
            current_prompt_id: None,
            created_via_new: false,
        },
        scrollback,
    )
}

/// One converted event as the message the handler takes off the wire.
pub(super) fn message(session_id: &str, fed: Fed) -> AcpClientMessage {
    let (response_tx, _rx) = tokio::sync::oneshot::channel();
    match fed.event {
        Event::Acp(update) => AcpClientMessage::SessionNotification(xai_acp_lib::AcpArgs {
            request: acp::SessionNotification::new(acp::SessionId::new(session_id), update).meta(Some(fed.meta)),
            response_tx,
        }),
        Event::Xai(update) => {
            let payload = SessionNotification {
                session_id: acp::SessionId::new(session_id),
                update,
                meta: Some(serde_json::Value::Object(fed.meta)),
            };
            let params = serde_json::value::to_raw_value(&payload).expect("session notification serializes");
            AcpClientMessage::ExtNotification(xai_acp_lib::AcpArgs {
                request: acp::ExtNotification::new("x.ai/session/update", params.into()),
                response_tx,
            })
        }
    }
}

/// Whether the active view is a read-only past session, or a subagent opened from one (the parent holds `trace_return`).
pub(crate) fn in_trace_view(app: &mut AppView) -> bool {
    let crate::app::app_view::ActiveView::Agent(id) = app.active_view else { return false };
    app.agents.get(&id).is_some_and(|a| a.trace_return.is_some())
}
