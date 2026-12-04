use super::*;

/// Update the activity label on a subagent's collapsed scrollback block.
/// Skips the write (and cache invalidation) when the label hasn't changed.
/// Most deltas keep the same label ("Responding" stays "Responding"), so the common case allocates nothing.
pub(super) fn sync_activity_label(
    scrollback: &mut crate::scrollback::state::ScrollbackState,
    entry_id: Option<crate::scrollback::entry::EntryId>,
    activity_label: Option<&str>,
) {
    if let Some(eid) = entry_id
        && let Some(entry) = scrollback.get_by_id_mut(eid)
        && let RenderBlock::Subagent(ref mut sb) = entry.block
        && sb.activity_label.as_deref() != activity_label
    {
        sb.activity_label = activity_label.map(str::to_owned);
        entry.invalidate_cache();
    }
}

/// Feed one child session update into the live preview of the child's block in its parent transcript.
pub(super) fn feed_subagent_preview(parent: &mut AgentView, child_key: &str, update: &acp::SessionUpdate) {
    let Some(info) = parent.subagent_sessions.get(child_key) else {
        return;
    };
    let Some(eid) = info.attempt.scrollback_entry_id else {
        return;
    };
    let mut changed = false;
    if let Some(entry) = parent.scrollback.get_by_id_mut(eid)
        && let RenderBlock::Subagent(ref mut sb) = entry.block
    {
        let before = sb.preview.revision();
        let was_empty = sb.preview.is_empty();
        sb.preview.ingest(update);
        if sb.preview.revision() != before {
            // The block became foldable with its first preview row: it starts unfolded, unless the user pinned a fold.
            if was_empty && !sb.preview.is_empty() && !entry.display_mode_pinned {
                entry.display_mode = crate::scrollback::DisplayMode::Expanded;
            }
            entry.invalidate_cache();
            changed = true;
        }
    }
    // The block grows with its preview and leaves the "N subagents" fold once it has one: re-measure and re-fold.
    if changed {
        parent.scrollback.mark_structurally_dirty(eid);
        parent.scrollback.mark_height_dirty(eid);
    }
}

/// Fan a subagent's computed activity label out to both places that show it, so the two can't drift.
/// Those are the collapsed scrollback block and the [`SubagentInfo`] backing the tasks pane and dashboard rows.
/// Once `finished` is set, only a clear (`None`) lands: buffered updates from the child race `SubagentFinished` and must not re-stamp the label.
pub(super) fn sync_subagent_activity(
    parent: &mut AgentView,
    child_key: &str,
    activity_label: Option<String>,
) {
    let Some(info) = parent.subagent_sessions.get_mut(child_key) else {
        return;
    };
    if info.is_finished() && activity_label.is_some() {
        return;
    }
    sync_activity_label(
        &mut parent.scrollback,
        info.attempt.scrollback_entry_id,
        activity_label.as_deref(),
    );
    info.attempt.activity_label = activity_label;
}

/// Resolve a subagent child view's live activity into the display label [`sync_subagent_activity`] stamps.
/// A child that is busy between activities shows "Waiting".
pub(super) fn subagent_activity_label(child_view: &AgentView) -> Option<String> {
    match child_view.resolve_turn_activity() {
        Some(a) => Some(crate::app::subagent::format_activity_label(&a)),
        None if child_view.session.state.is_busy() => Some("Waiting".to_string()),
        None => None,
    }
}

/// A Prime daemon `cancel_rlm_child` outcome landed.
/// `cancelled == false` (a declined cancel, or a daemon that could not be reached) means the child
/// may still be running: clear `pending_kill` so the row stops reading "cancelling" and becomes
/// killable again, and toast instead of waiting out the pending-kill timeout. A confirmed cancel
/// leaves `pending_kill` set on purpose: the roster's synthesized finish clears it, with the
/// timeout as the backstop.
pub(crate) fn note_prime_subagent_cancel_result(
    app: &mut AppView,
    session_id: &acp::SessionId,
    subagent_id: &str,
    cancelled: bool,
) {
    if cancelled {
        return;
    }
    let Some(matched) = find_session_match(app, session_id) else {
        return;
    };
    let agent_id = matched.agent_id();
    let child_key: &str = session_id.0.as_ref();
    {
        let Some(agent) = app.agents.get_mut(&agent_id) else {
            return;
        };
        let owner = if matches!(matched, SessionMatch::Child(_)) {
            let Some(child) = agent.descendant_view_for_live_update_mut(child_key) else {
                return;
            };
            child
        } else {
            agent
        };
        let Some(info) = owner
            .subagent_sessions
            .values_mut()
            .find(|info| info.subagent_id.as_ref() == subagent_id)
        else {
            return;
        };
        info.attempt.pending_kill = false;
        info.attempt.kill_requested_at = None;
    }
    if let Some(agent) = app.agents.get_mut(&agent_id) {
        agent.show_toast(&format!("✗ Prime didn't cancel {subagent_id}"));
    }
}

/// Synthesize a finish for a stuck row when a kill found nothing live to stop (otherwise `pending_kill` times out and the row reads "running").
/// `status` is the real terminal status for an already-finished orphan, else `"cancelled"`.
/// When the child had already finished, the retained terminal status wins over the call's default (`cancelled`).
pub(crate) fn finalize_killed_subagent(
    app: &mut AppView,
    session_id: &acp::SessionId,
    subagent_id: &str,
    attempt_id: Option<&str>,
    status: &str,
) -> bool {
    let Some(matched) = find_session_match(app, session_id) else {
        return false;
    };
    let agent_id = matched.agent_id();
    let child_key: &str = session_id.0.as_ref();
    let Some(agent) = app.agents.get_mut(&agent_id) else {
        return false;
    };
    let owner = if matches!(matched, SessionMatch::Child(_)) {
        let Some(child) = agent.descendant_view_for_live_update_mut(child_key) else {
            return false;
        };
        child
    } else {
        agent
    };
    let Some(info) = owner
        .subagent_sessions
        .values()
        .find(|info| info.subagent_id.as_ref() == subagent_id)
    else {
        return false;
    };
    if info.attempt.lifecycle.current_attempt_id() != attempt_id {
        return false;
    }
    let child_session_id = info.child_session_id.to_string();
    let attempt_id = attempt_id.map(str::to_owned);
    let update = if info.is_finished() {
        info.attempt
            .terminal_update(subagent_id, &child_session_id, status)
    } else {
        XaiSessionUpdate::SubagentFinished {
            subagent_id: subagent_id.to_owned(),
            attempt_id,
            child_session_id: child_session_id.clone(),
            status: status.to_owned(),
            error: None,
            tool_calls: 0,
            turns: 0,
            duration_ms: 0,
            tokens_used: 0,
            output: None,
            will_wake: false,
        }
    };
    let payload = SessionNotification {
        session_id: session_id.clone(),
        update,
        meta: None,
    };
    let Ok(params) = serde_json::value::to_raw_value(&payload) else {
        return false;
    };

    let notif = acp::ExtNotification::new("x.ai/session/update", params.into());
    handle_session_notification_with_origin(&notif, app, LifecycleOrigin::Reconciliation)
}
