//! When a session last changed: a saved one that is only looked at keeps the time it was saved with, until a new
//! message or work of its agent. The session list, the dashboard and the stored dashboard rows all read it from
//! [`crate::views::dashboard::row::top_level_last_change_at`].

use std::time::{Instant, SystemTime};

use super::agent_view::AgentView;
use super::app_view::AppView;
use crate::scrollback::block::RenderBlock;

impl AppView {
    /// The last change of a saved session, as the lists already read know it.
    pub(super) fn saved_session_change(&self, session_id: &str) -> Option<SystemTime> {
        // Replacing a view of the same session is no activity either.
        let open = self.agents.values().find(|agent| {
            agent
                .session
                .session_id
                .as_ref()
                .is_some_and(|id| &*id.0 == session_id)
        });
        if let Some(saved) = open.and_then(|agent| agent.saved_change_at) {
            return Some(saved);
        }
        let listed = self
            .session_sidebar
            .roster
            .iter()
            .chain(&self.leader_roster)
            .chain(&self.dashboard_local_sessions)
            .filter(|entry| entry.session_id == session_id)
            .map(|entry| entry.last_change_unix_ms);
        let picked = self
            .session_picker_entries
            .iter()
            .flatten()
            .filter(|entry| entry.id == session_id)
            .map(|entry| {
                entry
                    .last_active_at
                    .unwrap_or(entry.updated_at)
                    .timestamp_millis()
            });
        // A list read long ago may miss the latest change, so the newest answer counts.
        listed
            .chain(picked)
            .max()
            .filter(|ms| *ms > 0)
            .map(crate::util::system_time_from_unix_ms)
    }
}

impl AgentView {
    /// A saved session no list knew: its last timed message says when it changed.
    pub(super) fn note_replayed_change(&mut self) {
        if self.saved_change_at.is_some() || self.session.forked_from.is_some() {
            return;
        }
        self.saved_change_at = (0..self.scrollback.len())
            .rev()
            .filter_map(|index| self.scrollback.entry(index))
            .filter(|entry| {
                matches!(
                    entry.block,
                    RenderBlock::UserPrompt(_) | RenderBlock::AgentMessage(_)
                )
            })
            .find_map(|entry| entry.created_at)
            .map(SystemTime::from);
    }

    /// The session has work of its own from here on, so its age is this program's to measure.
    pub(super) fn note_session_work(&mut self) {
        self.saved_change_at = None;
    }

    /// The agent asked the user something now.
    pub(super) fn note_agent_asked(&mut self) {
        self.saved_change_at = None;
        self.last_active_at = Some(Instant::now());
    }
}
