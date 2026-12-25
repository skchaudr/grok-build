//! Turn ids of the native Grok agent host.
//!
//! The host names a turn it starts on its own, or for another client, `remote-turn-<uuid>` in `x.ai/queue/changed`.
//! The same turn's updates carry another id: `<uuid>` for another client's prompt, `<wake prompt id>#<uuid>` for a wake.
//! The broadcast id never comes back in a `turn_completed`, so a turn adopted under it can never end.

use crate::app::agent::AgentState;
use crate::app::agent_view::AgentView;

const REMOTE_TURN_PREFIX: &str = "remote-turn-";

/// True for an id that only `x.ai/queue/changed` uses. Such a turn is picked up from its first update instead.
pub(super) fn is_broadcast_only_id(prompt_id: &str) -> bool {
    prompt_id.starts_with(REMOTE_TURN_PREFIX)
}

/// Whether `running`, the id a broadcast gives the running turn, means the turn whose updates carry `prompt_id`.
pub(super) fn broadcast_names_turn(running: &str, prompt_id: &str) -> bool {
    if running == prompt_id {
        return true;
    }
    running
        .strip_prefix(REMOTE_TURN_PREFIX)
        .is_some_and(|uuid| {
            prompt_id == uuid
                || prompt_id
                    .rsplit_once('#')
                    .is_some_and(|(_, turn)| turn == uuid)
        })
}

/// A wake the pane took for a normal turn ends here: its `turn_completed` is the only end it gets.
/// The pane goes back to idle, so the caller closes the wake like any other and the held messages can go out.
pub(super) fn release_adopted_wake(agent: &mut AgentView, prompt_id: &str) {
    let held = agent
        .session
        .current_prompt_id
        .as_deref()
        .is_some_and(|current| broadcast_names_turn(current, prompt_id));
    if !held || agent.session.state.command_in_flight().is_some() {
        return;
    }
    agent.session.current_prompt_id = None;
    agent.session.state = AgentState::Idle;
    agent.turn_started_at = None;
}
