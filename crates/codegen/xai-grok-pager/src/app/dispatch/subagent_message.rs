//! Sending what is typed in a subagent's view to that subagent, and applying the answer.

use crate::app::actions::Effect;
use crate::app::agent::AgentId;
use crate::app::agent_view::{ChildMessageOutcome, ChildMessageRoute};
use crate::app::app_view::{ActiveView, AppView};
use crate::app::subagent::subagent_display_label;
use agent_client_protocol as acp;

const FINISHED_REASON: &str = "the agent has finished";
const NO_ROUTE_REASON: &str = "this agent cannot take messages";

pub(super) fn dispatch_send_subagent_message(
    app: &mut AppView,
    child_session_id: acp::SessionId,
    text: String,
    steer: bool,
) -> Vec<Effect> {
    let ActiveView::Agent(parent_id) = app.active_view else {
        return vec![];
    };
    let child_sid = child_session_id.0.to_string();
    let Some(owner) = app
        .agents
        .get_mut(&parent_id)
        .and_then(|root| root.descendant_parent_view_mut(&child_sid))
    else {
        return vec![];
    };
    let running = owner
        .subagent_sessions
        .get(child_sid.as_str())
        .is_some_and(|info| info.is_running());
    let Some(child) = owner.subagent_views.get_mut(child_sid.as_str()) else {
        return vec![];
    };
    let Some(route) = child.child_message_route() else {
        child.refuse_child_message(NO_ROUTE_REASON);
        return vec![];
    };
    // Pi reports a message to a finished child only as an extension error, so it is refused here.
    let is_pi = route == ChildMessageRoute::ChildSession;
    if is_pi && !running {
        child.refuse_child_message(FINISHED_REASON);
        return vec![];
    }
    let message_id = uuid::Uuid::new_v4().to_string();
    child.scrollback.enable_follow_mode();
    child.begin_child_message(message_id.clone(), &text, steer, running, is_pi);
    vec![Effect::SendSubagentMessage {
        parent_id,
        child_session_id,
        message_id,
        text,
        steer,
        route,
    }]
}

pub(super) fn handle_subagent_message_ack(
    app: &mut AppView,
    parent_id: AgentId,
    child_session_id: &acp::SessionId,
    message_id: &str,
    outcome: ChildMessageOutcome,
) -> Vec<Effect> {
    let child_sid: &str = child_session_id.0.as_ref();
    let Some(owner) = app
        .agents
        .get_mut(&parent_id)
        .and_then(|root| root.descendant_parent_view_mut(child_sid))
    else {
        return vec![];
    };
    let label = owner
        .subagent_sessions
        .get(child_sid)
        .map(subagent_display_label)
        .unwrap_or_else(|| "subagent".to_owned());
    if let Some(child) = owner.subagent_views.get_mut(child_sid) {
        child.finish_child_message(message_id, outcome, &label);
    }
    vec![]
}
