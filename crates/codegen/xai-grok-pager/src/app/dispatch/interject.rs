//! Mid-turn interjection dispatch: optimistic local echo, the `x.ai/interject` effect, and prompt-history recording.

use super::ctx::NO_SESSION_NOTICE;
use super::voice::voice_stop_on_submit;
use crate::app::actions::Effect;
use crate::app::agent::AgentId;
use crate::app::app_view::{ActiveView, AppView};
use crate::scrollback::block::RenderBlock;

/// Send a mid-turn interjection.
/// Pushes a standard user prompt block locally for instant feedback, records the text in prompt history, and clears the prompt.
/// The id is recorded in `self_interjection_ids` so `handle_interjection` drops the echo instead of rendering a duplicate.
pub(super) fn dispatch_interject(
    app: &mut AppView,
    text: String,
    images: Vec<crate::prompt_images::PastedImage>,
) -> Vec<Effect> {
    let ActiveView::Agent(id) = app.active_view else {
        return vec![];
    };
    dispatch_interject_on(app, id, text, images)
}

/// Same as [`dispatch_interject`], but targets `agent_id` instead of the focused pane.
/// Used when a `/btw` answer lands on a non-active session.
pub(super) fn dispatch_interject_on(
    app: &mut AppView,
    id: AgentId,
    text: String,
    images: Vec<crate::prompt_images::PastedImage>,
) -> Vec<Effect> {
    dispatch_interject_on_inner(app, id, text, images, /* user_submit */ true)
}

/// Wait-start / Enter flush, and messages from other agents: same wire send, without submit side effects (voice stop, history, toast).
pub(in crate::app) fn dispatch_interject_from_held_queue(
    app: &mut AppView,
    id: AgentId,
    text: String,
    images: Vec<crate::prompt_images::PastedImage>,
) -> Vec<Effect> {
    dispatch_interject_on_inner(app, id, text, images, /* user_submit */ false)
}

fn dispatch_interject_on_inner(
    app: &mut AppView,
    id: AgentId,
    text: String,
    images: Vec<crate::prompt_images::PastedImage>,
    user_submit: bool,
) -> Vec<Effect> {
    // Voice is app-wide and bound to the focused composer
    // A /btw answer on another session must not commit interim text or kill dictation on the pane the user is actually talking into
    if user_submit && matches!(app.active_view, ActiveView::Agent(active) if active == id) {
        app.peers.user_typed();
        // Hard-reset only; `text` may not be from the composer
        let _ = voice_stop_on_submit(app);
    }
    let reconnect_pending = app.reconnect_pending;
    let Some(agent) = app.agents.get_mut(&id) else {
        return vec![];
    };

    // Mid-outage guard: requeue locally instead of firing into a dead channel.
    if reconnect_pending {
        let queue_id = agent.session.next_queue_id;
        agent.session.next_queue_id += 1;
        agent
            .session
            .pending_prompts
            .push_front(crate::app::agent::QueuedPrompt {
                images,
                ..crate::app::agent::QueuedPrompt::plain(
                    queue_id,
                    &text,
                    crate::app::agent::QueueEntryKind::Prompt,
                )
            });
        agent.show_toast("Reconnecting, please wait...");
        return vec![];
    }

    if user_submit {
        agent.ephemeral_tip.clear_on_submit();
        agent.release_hook_block_hold();
    }

    let Some(session_id) = agent.session.session_id.clone() else {
        agent.show_toast(NO_SESSION_NOTICE);
        return vec![];
    };

    if user_submit {
        agent.record_prompt_in_history(&text);
        agent.scrollback.enable_follow_mode();
    }

    // Push a standard user prompt block locally for instant feedback ONLY when
    // no earlier steering row is already queued ahead of us in `shared_queue`.
    // When an earlier steer is still pending delivery, painting optimistically
    // here would place this newer steer ABOVE the earlier one in scrollback;
    // instead show it as an optimistic waiting row above the prompt and let
    // Pi's `x.ai/session/interjection` render both in delivery order.
    let interjection_id = uuid::Uuid::new_v4().to_string();
    let has_earlier_steer = agent
        .shared_queue
        .iter()
        .any(|entry| entry.kind == "steer");
    if !has_earlier_steer {
        agent.self_interjection_ids.insert(interjection_id.clone());
        let entry_id = agent.push_interjection_row(&text);
        agent
            .interjection_painted_blocks
            .insert(interjection_id.clone(), entry_id);
    }
    agent
        .interjection_retry_images
        .insert(interjection_id.clone(), images.clone());

    // The composer is NOT touched here: the producer that consumed composer text (the InterjectPrompt registry arm) clears it at the call site
    // Every other producer (Send now, edit-interject, plan review comments) carries non-composer text and must keep the user's draft/stash
    if user_submit {
        agent.show_toast(if has_earlier_steer {
            "Message waiting"
        } else {
            "Interjection sent"
        });
    }

    // Image-bearing interjection: build text and image content blocks via the same helper as the queued-prompt drain path
    // The helper covers orphan-placeholder recovery, the allowlist, and the size cap. Text-only stays on the legacy wire.
    let blocks = if images.is_empty() {
        None
    } else {
        let build = crate::prompt_images::build_content_blocks_with_workspace_report(
            text.clone(),
            images,
            Some(std::path::Path::new(&agent.session.cwd)),
        );
        app.pending_image_notices
            .extend(agent.skipped_image_send_notice(&build.skipped_display_numbers));
        Some(build.blocks)
    };

    if has_earlier_steer {
        let sid = session_id.0.to_string();
        app.push_optimistic_prompt_echo(&sid, &interjection_id, &text, "steer");
        let snapshot = app.shared_prompt_queue(&sid).cloned().unwrap_or_default();
        if let Some(agent) = app.agents.get_mut(&id) {
            agent.shared_queue = snapshot;
        }
    }

    vec![Effect::SendInterject {
        agent_id: id,
        session_id,
        text,
        interjection_id,
        blocks,
    }]
}

/// Cancel-and-send: send `text` (and images) as a fresh `sendNow` prompt so the shell cancels the running turn and runs it next.
/// The user block paints at dispatch (the arm hides the queue echo; the adoption reuses the block).
pub(super) fn dispatch_send_prompt_now(
    app: &mut AppView,
    text: String,
    images: Vec<crate::prompt_images::PastedImage>,
    image_notice: Option<String>,
) -> Vec<Effect> {
    // The composer that raised the notice is already cleared, so it shows even when the send bails below.
    app.pending_image_notices.extend(image_notice);
    // Hard-reset only; `text` may be a queue row, not the composer
    let _ = voice_stop_on_submit(app);
    let ActiveView::Agent(id) = app.active_view else {
        return vec![];
    };
    let reconnect_pending = app.reconnect_pending;
    let external_agent = app.external_agent;
    app.peers.user_typed();
    let Some(agent) = app.agents.get_mut(&id) else {
        return vec![];
    };
    agent.release_hook_block_hold();
    // Composer / queue-row / paste Send now all land here, not in dispatch_send_prompt_inner. Drop the credit-limit stash so Try Again cannot resubmit the blocked prompt after the user has moved on.
    // dispatch_send_prompt_inner. Drop the credit-limit stash so Try Again
    // cannot resubmit the blocked prompt after the user has moved on.
    agent.credit_limit_stashed_prompt = None;

    // Mid-outage guard (mirrors the plain prompt path): the producers already consumed the payload (composer text / queue row)
    // Requeue it locally instead of firing into a dead channel and losing the message
    if reconnect_pending {
        let queue_id = agent.session.next_queue_id;
        agent.session.next_queue_id += 1;
        agent
            .session
            .pending_prompts
            .push_front(crate::app::agent::QueuedPrompt {
                images,
                ..crate::app::agent::QueuedPrompt::plain(
                    queue_id,
                    &text,
                    crate::app::agent::QueueEntryKind::Prompt,
                )
            });
        agent.show_toast("Reconnecting, please wait...");
        return vec![];
    }

    // Submitting retires any edit-contextual ephemeral tip.
    agent.ephemeral_tip.clear_on_submit();

    // External ACP agents (`grok claude`, pi) implement neither `_meta.sendNow` nor `x.ai/interject`, and a concurrent session/prompt races the running one
    if external_agent {
        return dispatch_external_steer(app, id, text, images);
    }

    let Some(session_id) = agent.session.session_id.clone() else {
        agent.show_toast(NO_SESSION_NOTICE);
        return vec![];
    };

    agent.record_prompt_in_history(&text);

    let prompt_id = uuid::Uuid::new_v4().to_string();
    // Self-originated: the ACP gate must treat this prompt's deltas as ours.
    agent.note_self_originated_prompt(&prompt_id);
    // Expect the shell's send-now cancel so the turn-end handling suppresses its marker
    super::queue::arm_send_now_and_paint_dispatched(agent, &prompt_id, &text, external_agent);

    let build = crate::prompt_images::build_content_blocks_with_workspace_report(
        text.clone(),
        images,
        Some(std::path::Path::new(&agent.session.cwd)),
    );
    app.pending_image_notices
        .extend(agent.skipped_image_send_notice(&build.skipped_display_numbers));
    let blocks = build.blocks;

    // Optimistic queue-pane echo, reconciled by the shell's queue broadcast.
    let sid_str = session_id.0.to_string();
    super::queue::push_server_queue_echo(app, id, &sid_str, &prompt_id, &text, "prompt");
    crate::unified_log::info(
        "prompt.send_now",
        Some(&sid_str),
        Some(serde_json::json!({ "len": text.len(), "prompt_id": prompt_id })),
    );

    vec![Effect::SendPromptNow {
        agent_id: id,
        session_id,
        blocks,
        prompt_id,
    }]
}

/// External-agent send now.
/// When initialize advertised `_meta.steering.supported` and a turn is running, inject `_session/steering` and leave the turn and its children alone.
/// Otherwise cancel-and-send: the steer goes to the FRONT of the local queue, flagged to drain alone, then the running turn gets a plain `session/cancel` (the Esc path).
/// When the cancelled `session/prompt` resolves, the ordinary turn-end drain sends the steer first; other queued rows keep waiting their turn.
/// Idle: the same front push drains straight away, i.e. a normal send. Steering is not used while idle.
fn dispatch_external_steer(
    app: &mut AppView,
    id: AgentId,
    text: String,
    images: Vec<crate::prompt_images::PastedImage>,
) -> Vec<Effect> {
    let ui_pref = super::turn::effective_cancel_subagents_preference(None, &app.current_ui);
    let inject = app.session_steering_supported
        && app.agents.get(&id).is_some_and(|agent| {
            agent.session.session_id.is_some()
                && agent.can_send_now()
                && !agent.session.state.is_cancelling()
        });
    if inject {
        return dispatch_session_steer(app, id, text, images);
    }
    let Some(agent) = app.agents.get_mut(&id) else {
        return vec![];
    };
    if agent.session.session_id.is_none() {
        agent.show_toast(NO_SESSION_NOTICE);
        return vec![];
    }
    agent.record_prompt_in_history(&text);
    agent.scrollback.enable_follow_mode();
    let queue_id = agent.session.next_queue_id;
    agent.session.next_queue_id += 1;
    agent
        .session
        .pending_prompts
        .push_front(crate::app::agent::QueuedPrompt {
            images,
            steer: true,
            ..crate::app::agent::QueuedPrompt::plain(
                queue_id,
                &text,
                crate::app::agent::QueueEntryKind::Prompt,
            )
        });
    crate::unified_log::info(
        "prompt.external_steer",
        agent.session.session_id.as_ref().map(|s| s.0.as_ref()),
        Some(serde_json::json!({
            "len": text.len(),
            "turn_running": agent.can_send_now(),
            "already_cancelling": agent.session.state.is_cancelling(),
        })),
    );
    if agent.session.state.is_cancelling() {
        // A cancel is already in flight (Esc then chord): its turn end drains the steer
        agent.show_toast("Steering: waiting for the current turn to stop");
        return vec![];
    }
    if !agent.can_send_now() {
        return super::queue::maybe_drain_queue_and_note_peek(app, id);
    }
    let cancel_subagents = agent
        .cancel_subagents_preference
        .or(ui_pref)
        .unwrap_or(true);
    agent.show_toast("Steering: cancelled current turn");
    // The non-empty queue keeps cancel-rewind from pulling the running prompt back into the composer
    super::turn::do_cancel_turn(
        app,
        cancel_subagents,
        crate::app::cancel_latency::CancelOrigin::UserGesture,
    )
}

/// Inject the steer into the running turn. The adapter drops the steered user echo, so the settle handler paints it.
fn dispatch_session_steer(
    app: &mut AppView,
    id: AgentId,
    text: String,
    images: Vec<crate::prompt_images::PastedImage>,
) -> Vec<Effect> {
    let Some(agent) = app.agents.get_mut(&id) else {
        return vec![];
    };
    let Some(session_id) = agent.session.session_id.clone() else {
        agent.show_toast(NO_SESSION_NOTICE);
        return vec![];
    };
    agent.record_prompt_in_history(&text);
    agent.scrollback.enable_follow_mode();
    let build = crate::prompt_images::build_content_blocks_with_workspace_report(
        text.clone(),
        images,
        Some(std::path::Path::new(&agent.session.cwd)),
    );
    app.pending_image_notices
        .extend(agent.skipped_image_send_notice(&build.skipped_display_numbers));
    agent.show_toast("Steering current turn");
    crate::unified_log::info(
        "prompt.session_steer",
        Some(session_id.0.as_ref()),
        Some(serde_json::json!({
            "len": text.len(),
            "blocks": build.blocks.len(),
        })),
    );
    vec![Effect::SteerSession {
        agent_id: id,
        session_id,
        blocks: build.blocks,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::actions::Action;
    use crate::app::agent::AgentId;
    use crate::app::dispatch::router::dispatch;
    use crate::app::dispatch::tests::test_app_with_agent;
    use agent_client_protocol as acp;

    /// Composer-clear ownership: dispatch NEVER touches the composer.
    /// The only composer-text producer (the InterjectPrompt registry arm) clears it at the call site.
    /// Every other producer (Send now, edit-interject, plan review comments) carries non-composer text whose draft/stash must survive dispatch.
    #[test]
    fn interject_dispatch_never_touches_the_composer() {
        let mut app = test_app_with_agent();
        let id = AgentId(0);

        // Unrelated draft survives a plain interject.
        app.agents
            .get_mut(&id)
            .unwrap()
            .prompt
            .set_text("stashed draft");
        let effects = dispatch(
            Action::Interject {
                text: "edited body".into(),
                images: vec![],
            },
            &mut app,
        );
        assert!(matches!(effects.as_slice(), [Effect::SendInterject { .. }]));
        assert_eq!(app.agents.get(&id).unwrap().prompt.text(), "stashed draft");

        // Edited-queued interject: fire-and-forget, composer untouched.
        let effects = dispatch(
            Action::QueueInterjectShared {
                id: "p1".into(),
                expected_version: 1,
                new_text: Some("edited body".into()),
            },
            &mut app,
        );
        assert!(matches!(
            effects.as_slice(),
            [Effect::QueueInterject { .. }]
        ));
        assert_eq!(app.agents.get(&id).unwrap().prompt.text(), "stashed draft");

        // Even a composer that equals the interjected text is preserved; the InterjectPrompt arm already cleared it for the composer path
        app.agents.get_mut(&id).unwrap().prompt.set_text("send me");
        let _ = dispatch(
            Action::Interject {
                text: "send me".into(),
                images: vec![],
            },
            &mut app,
        );
        assert_eq!(app.agents.get(&id).unwrap().prompt.text(), "send me");
    }

    /// External agent (`grok claude`) mid-turn: an external app with a running turn and two plain local follow-ups queued.
    fn external_running_app() -> crate::app::app_view::AppView {
        let mut app = test_app_with_agent();
        app.external_agent = true;
        let agent = app.agents.get_mut(&AgentId(0)).unwrap();
        agent.session.state = crate::app::agent::AgentState::TurnRunning;
        agent.session.current_prompt_id = Some("p1".into());
        agent.front_message_committed = true;
        agent.session.enqueue_prompt("queued one".into());
        agent.session.enqueue_prompt("queued two".into());
        app
    }

    fn queued_texts(app: &crate::app::app_view::AppView) -> Vec<(String, bool)> {
        app.agents[&AgentId(0)]
            .session
            .pending_prompts
            .iter()
            .map(|p| (p.text.clone(), p.steer))
            .collect()
    }

    /// External send now = cancel-and-send: one plain `session/cancel`, the steer at the queue front, no `x.ai/interject` / `sendNow`.
    #[test]
    fn external_interject_chord_cancels_and_front_queues_steer() {
        let mut app = external_running_app();
        let effects = dispatch(
            Action::SendPromptNow {
                text: "steer here".into(),
                images: vec![],
                image_notice: None,
            },
            &mut app,
        );
        assert!(
            matches!(
                effects.as_slice(),
                [Effect::CancelTurn {
                    rewind_prompt_id: None,
                    ..
                }]
            ),
            "expected exactly a plain cancel, got {effects:?}"
        );
        assert!(!effects.iter().any(|e| matches!(
            e,
            Effect::SendInterject { .. }
                | Effect::SendPromptNow { .. }
                | Effect::QueueInterject { .. }
        )));
        assert_eq!(
            queued_texts(&app),
            vec![
                ("steer here".to_string(), true),
                ("queued one".to_string(), false),
                ("queued two".to_string(), false),
            ]
        );
        let agent = &app.agents[&AgentId(0)];
        assert!(agent.session.state.is_cancelling());
        assert_eq!(
            agent.toast.as_ref().map(|(m, _)| m.as_str()),
            Some("Steering: cancelled current turn")
        );
    }

    /// Claude parent steer, when initialize advertised `_meta.steering.supported`, injects into the running turn.
    /// It does not cancel, so background children stay up, and it does not front-queue a second send.
    #[test]
    fn external_parent_steer_uses_session_steering_when_adapter_supports_it() {
        let mut app = external_running_app();
        app.session_steering_supported = true;
        let effects = dispatch(
            Action::SendPromptNow {
                text: "steer here".into(),
                images: vec![],
                image_notice: None,
            },
            &mut app,
        );
        match effects.as_slice() {
            [Effect::SteerSession {
                agent_id,
                session_id,
                blocks,
            }] => {
                assert_eq!(*agent_id, AgentId(0));
                assert_eq!(session_id.0.as_ref(), "test-session");
                match blocks.first() {
                    Some(acp::ContentBlock::Text(t)) => assert_eq!(t.text, "steer here"),
                    other => panic!("expected a text block, got {other:?}"),
                }
            }
            other => panic!("expected SteerSession, got {other:?}"),
        }
        assert!(
            !effects
                .iter()
                .any(|e| matches!(e, Effect::CancelTurn { .. }))
        );
        let agent = &app.agents[&AgentId(0)];
        assert!(agent.session.state.is_turn_running());
        assert!(!agent.session.state.is_cancelling());
        assert_eq!(
            queued_texts(&app),
            vec![
                ("queued one".to_string(), false),
                ("queued two".to_string(), false),
            ]
        );
        assert_eq!(
            agent.toast.as_ref().map(|(m, _)| m.as_str()),
            Some("Steering current turn")
        );
    }

    /// Idle external send-now stays a normal prompt even when the adapter can steer. Steering is for an in-flight turn.
    #[test]
    fn external_steer_idle_stays_a_normal_send_when_steering_supported() {
        let mut app = test_app_with_agent();
        app.external_agent = true;
        app.session_steering_supported = true;
        let effects = dispatch(
            Action::SendPromptNow {
                text: "hello".into(),
                images: vec![],
                image_notice: None,
            },
            &mut app,
        );
        assert!(
            !effects.iter().any(|e| matches!(
                e,
                Effect::CancelTurn { .. } | Effect::SteerSession { .. }
            ))
        );
        assert!(
            effects.iter().any(|e| matches!(
                e,
                Effect::SendPrompt { .. } | Effect::SendPromptBlocks { .. }
            )),
            "got {effects:?}"
        );
    }

    /// A cancel already in flight keeps the wait-and-drain path. Injecting into a turn that is stopping would race the cancel.
    #[test]
    fn external_steer_while_cancelling_waits_even_when_steering_supported() {
        let mut app = external_running_app();
        app.session_steering_supported = true;
        app.agents.get_mut(&AgentId(0)).unwrap().session.state =
            crate::app::agent::AgentState::TurnCancelling;
        let effects = dispatch(
            Action::SendPromptNow {
                text: "steer here".into(),
                images: vec![],
                image_notice: None,
            },
            &mut app,
        );
        assert!(
            !effects
                .iter()
                .any(|e| matches!(e, Effect::SteerSession { .. } | Effect::CancelTurn { .. }))
        );
        assert_eq!(
            queued_texts(&app).first().map(|(t, steer)| (t.as_str(), *steer)),
            Some(("steer here", true))
        );
    }

    /// The adapter drops the steered user echo, so the host paints the line and leaves the turn running.
    #[test]
    fn session_steer_injected_paints_user_line_without_cancelling() {
        let mut app = external_running_app();
        let effects = dispatch(
            Action::TaskComplete(crate::app::actions::TaskResult::SessionSteerSettled {
                agent_id: AgentId(0),
                text: "steer here".into(),
                blocks: vec![acp::ContentBlock::Text(acp::TextContent::new("steer here"))],
                outcome: crate::app::actions::SessionSteerOutcome::Injected,
            }),
            &mut app,
        );
        assert!(effects.is_empty(), "got {effects:?}");
        let agent = &app.agents[&AgentId(0)];
        assert!(agent.session.state.is_turn_running());
        assert_eq!(queued_texts(&app).len(), 2);
        let last_user = (0..agent.scrollback.len()).rev().find_map(|i| {
            match &agent.scrollback.entry(i)?.block {
                RenderBlock::UserPrompt(p) => Some(p.text.clone()),
                _ => None,
            }
        });
        assert_eq!(last_user.as_deref(), Some("steer here"));
    }

    /// `promptRequired` while the pane still shows a running turn queues the text and does not cancel children.
    #[test]
    fn session_steer_prompt_required_queues_without_cancelling_when_turn_running() {
        let mut app = external_running_app();
        let effects = dispatch(
            Action::TaskComplete(crate::app::actions::TaskResult::SessionSteerSettled {
                agent_id: AgentId(0),
                text: "steer here".into(),
                blocks: vec![acp::ContentBlock::Text(acp::TextContent::new("steer here"))],
                outcome: crate::app::actions::SessionSteerOutcome::PromptRequired,
            }),
            &mut app,
        );
        assert!(
            !effects
                .iter()
                .any(|e| matches!(e, Effect::CancelTurn { .. } | Effect::SendPrompt { .. } | Effect::SendPromptBlocks { .. }))
        );
        assert!(app.agents[&AgentId(0)].session.state.is_turn_running());
        assert_eq!(
            queued_texts(&app).first().map(|(t, steer)| (t.as_str(), *steer)),
            Some(("steer here", false))
        );
    }

    /// The cancelled turn's response drains the steer first and alone (even with combine on); the other rows wait their turn.
    #[test]
    fn external_interject_steer_drains_first_after_cancelled_turn() {
        let mut app = external_running_app();
        let prev_combine = crate::appearance::cache::load_combine_queued_prompts();
        crate::appearance::cache::set_combine_queued_prompts(true);
        let _ = dispatch(
            Action::SendPromptNow {
                text: "steer here".into(),
                images: vec![],
                image_notice: None,
            },
            &mut app,
        );
        let effects = dispatch(
            Action::TaskComplete(crate::app::actions::TaskResult::PromptResponse {
                agent_id: AgentId(0),
                result: Ok(acp::PromptResponse::new(acp::StopReason::Cancelled)),
                http_status: None,
                prompt_id: Some("p1".into()),
            }),
            &mut app,
        );
        crate::appearance::cache::set_combine_queued_prompts(prev_combine);
        let sent: Vec<String> = effects
            .iter()
            .filter_map(|e| match e {
                Effect::SendPrompt { text, .. } => Some(text.clone()),
                Effect::SendPromptBlocks { blocks, .. } => match blocks.first() {
                    Some(acp::ContentBlock::Text(t)) => Some(t.text.clone()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(sent, vec!["steer here".to_string()], "effects: {effects:?}");
        assert!(
            !effects
                .iter()
                .any(|e| matches!(e, Effect::SendPromptNow { .. }))
        );
        assert_eq!(
            queued_texts(&app),
            vec![
                ("queued one".to_string(), false),
                ("queued two".to_string(), false),
            ]
        );
        let agent = &app.agents[&AgentId(0)];
        assert!(
            agent.session.state.is_turn_running(),
            "steer runs as the next turn"
        );
        // Painted as a normal user prompt
        let last_user = (0..agent.scrollback.len()).rev().find_map(|i| {
            match &agent.scrollback.entry(i)?.block {
                RenderBlock::UserPrompt(p) => Some((p.text.clone(), p.is_interjection)),
                _ => None,
            }
        });
        assert_eq!(last_user, Some(("steer here".to_string(), false)));
    }

    /// External, idle: send now is just a normal send (no cancel).
    #[test]
    fn external_interject_idle_is_a_normal_send() {
        let mut app = test_app_with_agent();
        app.external_agent = true;
        let effects = dispatch(
            Action::SendPromptNow {
                text: "hello".into(),
                images: vec![],
                image_notice: None,
            },
            &mut app,
        );
        assert!(
            !effects
                .iter()
                .any(|e| matches!(e, Effect::CancelTurn { .. } | Effect::SendPromptNow { .. }))
        );
        assert!(
            effects.iter().any(|e| matches!(
                e,
                Effect::SendPrompt { .. } | Effect::SendPromptBlocks { .. }
            )),
            "got {effects:?}"
        );
        assert!(app.agents[&AgentId(0)].session.pending_prompts.is_empty());
    }

    /// Native (non-external) send now is unchanged: the `sendNow` prompt, no cancel, nothing front-queued.
    #[test]
    fn native_interject_send_now_unchanged() {
        let mut app = external_running_app();
        app.external_agent = false;
        let effects = dispatch(
            Action::SendPromptNow {
                text: "steer here".into(),
                images: vec![],
                image_notice: None,
            },
            &mut app,
        );
        assert!(
            matches!(effects.as_slice(), [Effect::SendPromptNow { .. }]),
            "got {effects:?}"
        );
        assert_eq!(queued_texts(&app).len(), 2);
    }

    /// Interjecting is a submit: it retires the active ephemeral tip.
    #[test]
    fn interject_clears_active_ephemeral_tip() {
        let mut app = test_app_with_agent();
        let id = AgentId(0);

        let agent = app.agents.get_mut(&id).unwrap();
        let _ = agent.ephemeral_tip.show(
            crate::tips::EphemeralTip::new("t", ratatui::text::Line::from("hint")),
            &mut std::collections::HashMap::new(),
        );
        assert!(agent.ephemeral_tip.is_active());

        let _ = dispatch(
            Action::Interject {
                text: "mid-turn note".into(),
                images: vec![],
            },
            &mut app,
        );
        assert!(
            !app.agents.get(&id).unwrap().ephemeral_tip.is_active(),
            "interject submit must clear the tip"
        );
    }

    /// A no-session interject still retires the tip: the clear runs before the "No active session" early return, matching the other submit paths.
    #[test]
    fn interject_without_session_still_clears_ephemeral_tip() {
        let mut app = test_app_with_agent();
        let id = AgentId(0);

        let agent = app.agents.get_mut(&id).unwrap();
        agent.session.session_id = None;
        let _ = agent.ephemeral_tip.show(
            crate::tips::EphemeralTip::new("t", ratatui::text::Line::from("hint")),
            &mut std::collections::HashMap::new(),
        );
        assert!(agent.ephemeral_tip.is_active());

        let effects = dispatch(
            Action::Interject {
                text: "mid-turn note".into(),
                images: vec![],
            },
            &mut app,
        );

        let agent = app.agents.get(&id).unwrap();
        assert!(
            !agent.ephemeral_tip.is_active(),
            "no-session interject must still clear the tip"
        );
        assert!(
            effects.is_empty(),
            "no-session interject dispatches no effects"
        );
        assert_eq!(
            agent.toast.as_ref().map(|(m, _)| m.as_str()),
            Some("No active session"),
            "no-session interject takes the 'No active session' path"
        );
    }

    /// Image-bearing interject builds structured blocks (Text first with the placeholder intact, then one Image block).
    /// No-image stays legacy (`blocks: None`) so the wire shape is byte-identical.
    #[test]
    fn interject_with_images_builds_blocks_text_first() {
        let mut app = test_app_with_agent();

        let mut img = crate::prompt_images::from_clipboard_data(&crate::clipboard::ImageData {
            data: vec![1, 2, 3],
            mime_type: "image/png".into(),
        });
        img.display_number = 1;

        let effects = dispatch(
            Action::Interject {
                text: "look at [Image #1] please".into(),
                images: vec![img],
            },
            &mut app,
        );
        match effects.as_slice() {
            [
                Effect::SendInterject {
                    text,
                    blocks: Some(blocks),
                    ..
                },
            ] => {
                assert_eq!(text, "look at [Image #1] please");
                assert_eq!(blocks.len(), 2);
                match &blocks.first().unwrap_or_else(|| panic!("missing index")) {
                    acp::ContentBlock::Text(tb) => {
                        assert!(tb.text.contains("[Image #1]"), "got {:?}", tb.text)
                    }
                    other => panic!("expected Text first, got {other:?}"),
                }
                assert!(matches!(
                    &blocks.get(1).unwrap_or_else(|| panic!("missing index")),
                    acp::ContentBlock::Image(_)
                ));
            }
            other => panic!("expected SendInterject with blocks, got {other:?}"),
        }

        let effects = dispatch(
            Action::Interject {
                text: "plain".into(),
                images: vec![],
            },
            &mut app,
        );
        assert!(matches!(
            effects.as_slice(),
            [Effect::SendInterject { blocks: None, .. }]
        ));
    }
}
