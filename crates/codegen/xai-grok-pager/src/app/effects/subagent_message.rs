//! Delivers a message typed in a subagent's view, over the route its agent offers.

use super::helpers::format_acp_error_for;
use super::{plain_prompt_content_block, prompt_request_meta};
use crate::app::agent_view::{ChildMessageOutcome, ChildMessageRoute};
use agent_client_protocol as acp;
use serde_json::{Value, json};
use xai_acp_lib::{AcpAgentTx, acp_send};

pub(super) struct Outgoing {
    pub(super) child_session_id: acp::SessionId,
    pub(super) message_id: String,
    pub(super) text: String,
    pub(super) steer: bool,
    pub(super) route: ChildMessageRoute,
    pub(super) screen_mode: Option<&'static str>,
    pub(super) is_api_key_auth: bool,
    pub(super) external_agent: Option<String>,
}

pub(super) async fn send(message: Outgoing, tx: &AcpAgentTx) -> ChildMessageOutcome {
    let Outgoing {
        child_session_id,
        message_id,
        text,
        steer,
        route,
        screen_mode,
        is_api_key_auth,
        external_agent,
    } = message;
    let describe = |error: &acp::Error| {
        format_acp_error_for(error, is_api_key_auth, external_agent.as_deref())
    };
    match route {
        ChildMessageRoute::ChildSession => {
            let mut meta = prompt_request_meta(&message_id, screen_mode)
                .as_object()
                .cloned()
                .unwrap_or_default();
            // The Pi adapter steers on `sendNow` and queues a follow-up otherwise.
            meta.insert("sendNow".to_owned(), Value::Bool(steer));
            let request = acp::PromptRequest::new(
                child_session_id,
                vec![plain_prompt_content_block(text, &[])],
            )
            .meta(meta);
            match acp_send(request, tx).await {
                Ok(_) => ChildMessageOutcome::Accepted,
                Err(error) => ChildMessageOutcome::Refused(describe(&error)),
            }
        }
        ChildMessageRoute::Address {
            parent_session_id,
            address,
        } => {
            let params = json!({
                "sessionId": parent_session_id.0.to_string(),
                "agentAddress": address,
                "queue": !steer,
                "content": [{ "type": "text", "text": text }],
            });
            let request = acp::ExtRequest::new(
                "x.ai/subagent/message",
                serde_json::value::to_raw_value(&params)
                    .expect("serialize subagent message params")
                    .into(),
            );
            match acp_send(request, tx).await {
                Ok(response) => read_outcome(response.0.get()),
                Err(error) if error.code == acp::ErrorCode::MethodNotFound => {
                    ChildMessageOutcome::Refused(
                        "messages to subagents are turned off ([features].active_agent_messages)"
                            .to_owned(),
                    )
                }
                Err(error) => ChildMessageOutcome::Refused(describe(&error)),
            }
        }
    }
}

/// Read `{"result":{"kind":...}}`, the shell's `SendSubagentMessageOutcome`.
fn read_outcome(raw: &str) -> ChildMessageOutcome {
    let Ok(envelope) = serde_json::from_str::<Value>(raw) else {
        return ChildMessageOutcome::Unconfirmed;
    };
    let result = &envelope["result"];
    let number = |field: &str| result[field].as_u64().unwrap_or_default();
    let reason = match result["kind"].as_str() {
        // `after_task`, and an arrival of `queued` at a busy agent, both wait for the current task to end.
        Some("after_task") => return ChildMessageOutcome::Queued,
        Some("accepted") if result["arrival"].as_str() == Some("queued") => {
            return ChildMessageOutcome::Queued;
        }
        Some("accepted") => return ChildMessageOutcome::Accepted,
        Some("needs_resume") => {
            "it was started in an earlier run; ask its parent to resume it first".to_owned()
        }
        Some("rejected") => "the agent is no longer available".to_owned(),
        Some("not_active") => "the agent is starting or finishing, try again".to_owned(),
        Some("unsupported_content") => "subagents take text only".to_owned(),
        Some("limit") => format!(
            "it is {} bytes and the limit is {}",
            number("observedBytes"),
            number("maxBytes")
        ),
        Some("not_accepted_before_deadline") => "the agent did not answer in time".to_owned(),
        Some("saturated") => format!(
            "{} messages are already waiting, try again",
            number("maxInFlight")
        ),
        Some("channel_closed") => "the agent has stopped".to_owned(),
        _ => match envelope["error"].as_str().or(result["message"].as_str()) {
            Some(error) => error.to_owned(),
            None => return ChildMessageOutcome::Unconfirmed,
        },
    };
    ChildMessageOutcome::Refused(reason)
}
