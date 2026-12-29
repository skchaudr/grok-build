//! The workflow hub's way into the trace view: an agent a step started, or an agent step running now. The hub waits
//! parked in `trace_return`, still polled, and Esc puts it back as it was.

use std::io;
use std::path::Path;

use xai_grok_traces::{SessionRow, Status, TraceIndex};

use super::standalone_traces::{open_claude_in, open_feed_in};
use crate::acp::acpx_feed;
use crate::acp::claude_feed::Fed;
use crate::acpx::bundle;
use crate::acpx::step_agents::{AgentStatus, StepAgent};
use crate::app::app_view::AppView;
use crate::views::acpx_modal::{AcpxModalState, LiveOpen, ReplayRequest};
use crate::views::modal::ActiveModal;
use crate::views::traces_modal::TracesModalState;

/// The run screen inside a parked hub modal.
pub(crate) fn run_screen(modal: &ActiveModal) -> Option<&AcpxModalState> {
    match modal {
        ActiveModal::Acpx { state } => Some(state.as_ref()),
        ActiveModal::Workbench { state } => state.run_screen(),
        _ => None,
    }
}

pub(crate) fn run_screen_mut(modal: &mut ActiveModal) -> Option<&mut AcpxModalState> {
    match modal {
        ActiveModal::Acpx { state } => Some(state.as_mut()),
        ActiveModal::Workbench { state } => state.run_screen_mut(),
        _ => None,
    }
}

pub(crate) fn open(app: &mut AppView, open: LiveOpen) {
    let index = TraceIndex::open(&xai_grok_traces::default_db_path())
        .map_err(|e| tracing::warn!(%e, "workflow hub: traces index open failed"))
        .ok();
    match open {
        LiveOpen::Agent(agent) => open_claude_in(app, agent_row(&agent, index.as_ref()), false),
        LiveOpen::Step(request) => open_step(app, request),
    }
    let Some(view) = super::ctx::get_active_agent_mut(app) else { return };
    // Not opened (its notice is on the hub): the hub is still the active modal.
    if !view.trace_return.as_ref().is_some_and(|modal| run_screen(modal).is_some()) {
        return;
    }
    if view.trace_row.as_ref().is_some_and(|(row, _)| row.status == Status::Active) {
        view.scrollback.goto_bottom();
    }
    // No other machines and no board: only what the view's own keys act with.
    view.trace_controls = Some(Box::new(TracesModalState::open_with_hosts(index, Vec::new())));
}

/// The agent as the traces index knows it, else from its update alone: a session it has not indexed yet opens too.
fn agent_row(agent: &StepAgent, index: Option<&TraceIndex>) -> SessionRow {
    let known = index
        .filter(|_| !agent.session_id.is_empty())
        .and_then(|index| index.session_by_harness_id(&agent.session_id).ok().flatten());
    let mut row = known.unwrap_or_else(|| SessionRow {
        id: xai_grok_traces::session_id(&agent.source, &agent.transcript.to_string_lossy()),
        source: agent.source.clone(),
        native_id: Some(agent.session_id.clone()).filter(|id| !id.is_empty()),
        status: Status::Completed,
        ..Default::default()
    });
    if agent.transcript.is_file() || row.file_path.as_os_str().is_empty() {
        row.file_path = agent.transcript.clone();
    }
    row.title = agent.label.clone();
    row.label = Some(agent.label.clone());
    row.cwd = agent.cwd.clone().or(row.cwd);
    if agent.status == AgentStatus::Running {
        row.status = Status::Active;
    }
    row
}

/// A running agent step. Its id carries where the step began in its session, and no end: see [`step_feed`].
fn open_step(app: &mut AppView, request: ReplayRequest) {
    let start = request.range.map_or(0, |(start, _)| start);
    let id = format!("acpx:{}:{start}-", request.session_id);
    let row = SessionRow {
        id: id.clone(),
        source: "acpx".into(),
        title: request.title,
        file_path: request.events_path,
        status: Status::Active,
        ..Default::default()
    };
    let feed = match step_feed(&id, &row.file_path) {
        // Nothing written yet: the view opens empty and fills.
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        feed => feed,
    };
    open_feed_in(app, id, row, feed, false);
}

/// The events of an `acpx:<session>:<start>-<end>` row. An open end is the running step's: it closes where the step
/// is recorded to have ended, so the session's next step does not run on into this view.
pub(super) fn step_feed(id: &str, events: &Path) -> io::Result<Vec<Fed>> {
    let range = id.strip_prefix("acpx:").and_then(|rest| {
        let (session, range) = rest.rsplit_once(':')?;
        let (start, end) = range.split_once('-')?;
        let start: u64 = start.parse().ok()?;
        let end = end.parse().ok().or_else(|| recorded_end(events, session, start)).unwrap_or(u64::MAX);
        Some((start, end))
    });
    acpx_feed::convert(events, range, id)
}

/// `events` is `<run>/sessions/<session>/events.ndjson`.
fn recorded_end(events: &Path, session: &str, start: u64) -> Option<u64> {
    let run = bundle::load_run(events.ancestors().nth(3)?).ok()?;
    run.steps
        .iter()
        .filter_map(|step| step.conversation.as_ref())
        .filter(|conv| conv.session_id == session && conv.event_start_seq >= start)
        .min_by_key(|conv| conv.event_start_seq)
        .map(|conv| conv.event_end_seq)
}

/// A step's agent as a row of the "Also live" strip.
pub(crate) fn strip_row(agent: &StepAgent) -> SessionRow {
    SessionRow {
        id: format!("hub:{}:{}", agent.attempt_id, agent.key),
        source: agent.source.clone(),
        title: agent.label.clone(),
        label: Some(agent.label.clone()),
        cwd: agent.cwd.clone(),
        now: Some(agent.line.clone()).filter(|line| !line.is_empty()),
        last_event_at: agent.at_ms,
        updated_at: agent.at_ms,
        status: Status::Active,
        ..Default::default()
    }
}

/// Tab in a view opened from the hub: the step's next running agent, which Esc then finds selected.
pub(super) fn next(app: &mut AppView, back: bool) {
    let Some(view) = super::ctx::get_active_agent_mut(app) else { return };
    let Some(hub) = view.trace_return.as_mut().and_then(run_screen_mut) else { return };
    let Some(agent) = hub.next_running_agent(back) else { return };
    hub.pick_agent(&agent.key);
    super::standalone_traces::leave_view(app);
    open(app, LiveOpen::Agent(agent));
}

/// The one-second tick of a view opened from the hub: the parked hub follows its run, and the view hears from it how
/// its agent is doing. True when the view changed.
pub(crate) fn tick(app: &mut AppView) -> bool {
    let Some(view) = super::ctx::get_active_agent_mut(app) else { return false };
    let Some(modal) = view.trace_return.as_mut() else { return false };
    match modal {
        ActiveModal::Acpx { state } => state.poll(),
        ActiveModal::Workbench { state } => state.poll(),
        _ => return false,
    };
    let Some(controls) = view.trace_controls.as_mut() else { return false };
    // The strip and the header's age move with every tick.
    let _ = controls.poll_control();
    let agent = run_screen(modal).and_then(AcpxModalState::picked_agent);
    if let (Some(agent), Some((row, _))) = (agent, view.trace_row.as_mut())
        && row.source != "acpx"
    {
        if agent.status != AgentStatus::Running {
            row.status = Status::Completed;
        }
        // Sessions started without the traces hooks leave no receipts to tell by.
        if let Some(live) = view.trace_live.as_mut().filter(|live| live.life == "unknown") {
            live.life = match agent.status {
                AgentStatus::Running => "alive",
                AgentStatus::Failed => "failed",
                AgentStatus::Completed | AgentStatus::Stopped => "ended",
            }
            .to_string();
        }
    }
    true
}
