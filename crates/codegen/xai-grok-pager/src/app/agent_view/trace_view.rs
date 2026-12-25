//! A read-only trace view (`/traces`, `grok traces`): the row it shows and the running sessions beside it.

use xai_grok_traces::SessionRow;

use super::AgentView;
use crate::app::dispatch::hub_live;
use crate::views::acpx_modal::AcpxModalState;
use crate::views::modal::ActiveModal;
use crate::views::shortcuts_bar::HintItem;
use crate::views::traces_modal::TracesModalState;

impl AgentView {
    /// The sessions list parked behind this view; it keeps polling, so its live rows stay current.
    /// A view opened from the workflow hub has no list; `trace_controls` stands in for it.
    pub(crate) fn parked_traces(&self) -> Option<&TracesModalState> {
        match self.trace_return.as_ref()? {
            ActiveModal::Traces { state } => Some(state.as_ref()),
            _ => self.trace_controls.as_deref(),
        }
    }

    /// The run screen of the workflow hub parked behind this view.
    pub(crate) fn parked_hub(&self) -> Option<&AcpxModalState> {
        hub_live::run_screen(self.trace_return.as_ref()?)
    }

    /// The button that leaves this view names where it goes.
    pub(crate) fn trace_back_label(&self) -> &'static str {
        match self.trace_return {
            Some(ActiveModal::Acpx { .. } | ActiveModal::Workbench { .. }) => "[Workflows]",
            _ => "[Traces]",
        }
    }

    /// What `?` lists in this view.
    pub(crate) fn trace_key_hints(&self) -> Vec<HintItem> {
        let lines = super::line_mode::lines_mode();
        if self.parked_hub().is_some() {
            crate::views::traces_modal::hub_view_hints(lines)
        } else {
            crate::views::traces_modal::trace_view_hints(lines)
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
    /// From the workflow hub: the step's other running agents.
    pub(crate) fn trace_live_others(&self) -> Vec<SessionRow> {
        if let Some(hub) = self.parked_hub() {
            let picked = hub.picked_agent().map(|agent| agent.key.as_str());
            let others = hub.running_agents().into_iter().filter(|agent| Some(agent.key.as_str()) != picked);
            return others.map(hub_live::strip_row).collect();
        }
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
        if let Some(hub) = self.parked_hub() {
            return hub.next_running_agent(back).map(|agent| hub_live::strip_row(&agent));
        }
        self.parked_traces()?.next_live(&self.trace_session_id()?, back)
    }
}

impl AgentView {
    pub(crate) fn parked_traces_mut(&mut self) -> Option<&mut TracesModalState> {
        match self.trace_return.as_mut()? {
            ActiveModal::Traces { state } => Some(state.as_mut()),
            _ => self.trace_controls.as_deref_mut(),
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
        // The deck belongs to the traces list.
        let has_deck = matches!(self.trace_return, Some(ActiveModal::Traces { .. }));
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
        if has_deck
            && key.code == KeyCode::Char('v')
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
        // The hub tells the view how its agent is doing; its stand-in list is as old as the view.
        if self.parked_hub().is_some() {
            return Some(row);
        }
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
