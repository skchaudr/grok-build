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

    /// The running session on this machine Tab (Shift+Tab with `back`) moves to.
    pub(crate) fn trace_next_live(&self, back: bool) -> Option<SessionRow> {
        self.parked_traces()?.next_live(&self.trace_session_id()?, back)
    }
}
