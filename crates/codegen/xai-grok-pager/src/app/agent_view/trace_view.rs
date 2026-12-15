//! A read-only trace view (`/traces`, `grok traces`): the row it shows and the running sessions beside it.

use xai_grok_traces::SessionRow;

use super::AgentView;
use crate::views::modal::ActiveModal;
use crate::views::traces_modal::TracesModalState;

impl AgentView {
    /// The sessions list parked behind this view; it keeps polling, so its live rows stay current.
    pub(crate) fn parked_traces(&self) -> Option<&TracesModalState> {
        match self.trace_return.as_ref()? {
            ActiveModal::Traces { state } => Some(state.as_ref()),
            _ => None,
        }
    }

    /// The id this view's session has in the traces index.
    pub(crate) fn trace_session_id(&self) -> Option<String> {
        if let Some((row, _)) = &self.trace_row {
            return Some(row.id.clone());
        }
        self.session.session_id.as_ref().map(|id| id.0.to_string())
    }

    /// Other running sessions, for the "Also live" strip. Empty outside a trace view.
    pub(crate) fn trace_live_others(&self) -> Vec<SessionRow> {
        match (self.parked_traces(), self.trace_session_id()) {
            (Some(state), Some(id)) => state.live_others(&id),
            _ => Vec::new(),
        }
    }

    /// Which of the strip's sessions wait at their prompt.
    pub(crate) fn trace_live_waiting(&self) -> std::collections::HashSet<String> {
        self.parked_traces().map(|s| s.waiting_ids()).unwrap_or_default()
    }

    /// The running session on this machine Tab (Shift+Tab with `back`) moves to.
    pub(crate) fn trace_next_live(&self, back: bool) -> Option<SessionRow> {
        self.parked_traces()?.next_live(&self.trace_session_id()?, back)
    }
}

impl AgentView {
    fn parked_traces_mut(&mut self) -> Option<&mut TracesModalState> {
        match self.trace_return.as_mut()? {
            ActiveModal::Traces { state } => Some(state.as_mut()),
            _ => None,
        }
    }

    /// Keys traces adds to its view: the steer line while typed, `?` for its keys, and on a running session `J` jump,
    /// `x` stop, `s` steer (on an ended one `J` stays the scrollback's next turn). `None`: not one here.
    pub(crate) fn trace_control_key(&mut self, key: &crossterm::event::KeyEvent) -> Option<crate::app::app_view::InputOutcome> {
        use crate::app::app_view::InputOutcome;
        use crossterm::event::{KeyCode, KeyModifiers};
        if self.trace_return.is_none()
            || self.active_subagent.is_some()
            || !self.is_bare_scrollback()
            || !self.no_input_overlay_pending()
            || self.side_panel.has_keys()
        {
            return None;
        }
        let row = self.trace_row.as_ref().map(|(r, _)| r.clone());
        let state = self.parked_traces_mut()?;
        // The list's copy is current: the view's row was taken when it opened.
        let row = row.map(|r| state.fresh(r));
        if state.confirming() {
            return Some(state.confirm_key(key));
        }
        if state.steering() {
            return Some(state.steer_key(key));
        }
        if state.help {
            state.help = false;
            return Some(InputOutcome::Changed);
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return None;
        }
        if key.code == KeyCode::Char('?') {
            state.help = true;
            return Some(InputOutcome::Changed);
        }
        // `v`: this session on the follow deck (the deck's `v` comes back).
        if key.code == KeyCode::Char('v')
            && key.modifiers.is_empty()
            && let Some(row) = row.clone()
        {
            return Some(InputOutcome::Action(crate::app::actions::Action::TracesOpenDeck(Box::new(row))));
        }
        // Running, open in acpx, or recently written: the same rows the list badges. Otherwise `J` stays the
        // scrollback's next turn.
        if !row.as_ref().is_some_and(|r| state.owner(r).is_some()) {
            return None;
        }
        state.control_key(row, key)
    }

    /// A warning that a key would act on the session is up (drawn as a bar, not a status line).
    pub(crate) fn trace_confirming(&self) -> bool {
        self.parked_traces().is_some_and(|s| s.confirming())
    }

    /// The steer line being typed, or what the last jump, stop or steer said, for the row above the "Also live" strip.
    pub(crate) fn trace_status_line(&self) -> Option<String> {
        self.parked_traces()?.control_line()
    }

    /// The viewed session as the parked list has it now (its status and counts move), else as it was opened.
    pub(crate) fn trace_fresh_row(&self) -> Option<SessionRow> {
        let row = self.trace_row.as_ref()?.0.clone();
        Some(match self.parked_traces() {
            Some(state) => state.fresh(row),
            None => row,
        })
    }

    /// The viewed session's subagents, from the parked list.
    pub(crate) fn trace_children(&self, id: &str) -> Vec<SessionRow> {
        self.parked_traces().map(|s| s.children_of(id)).unwrap_or_default()
    }

    /// `?` is up in this view.
    pub(crate) fn trace_help(&self) -> bool {
        self.parked_traces().is_some_and(|s| s.help)
    }
}
