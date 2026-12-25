//! A step always has its Output, Prompt and Response tabs. One that recorded nothing for a tab
//! says so there, instead of the tab being missing.

use std::path::Path;

use super::{InspectorState, TabEntry, TabKind};
use crate::acpx::bundle::{FlowNode, Step};

const CORE_TABS: [TabKind; 3] = [TabKind::Output, TabKind::Prompt, TabKind::Response];

impl TabKind {
    /// What an empty tab of this kind says.
    pub(super) fn empty_text(self) -> &'static str {
        match self {
            Self::Output => "This step has no output.",
            Self::Prompt => "No prompt was recorded for this step.",
            Self::Response => "No response was recorded for this step.",
            _ => "(empty)",
        }
    }
}

impl InspectorState {
    /// The inspector as the run screen opens it: `new`, with the three core tabs always there.
    pub fn with_core_tabs(
        run_dir: &Path,
        step: Step,
        node: Option<FlowNode>,
        position: (usize, usize),
    ) -> Self {
        let mut state = Self::new(run_dir, step, node, position);
        state.keep_core_tabs();
        state
    }

    fn keep_core_tabs(&mut self) {
        let active = self.tabs.get(self.active_tab).map(|tab| tab.kind);
        for (at, kind) in CORE_TABS.into_iter().enumerate() {
            if self.tabs.iter().any(|tab| tab.kind == kind) {
                continue;
            }
            let at = at.min(self.tabs.len());
            self.tabs.insert(
                at,
                TabEntry {
                    kind,
                    text: String::new(),
                    is_empty_artifact: true,
                    scroll_y: 0,
                    cursor: 0,
                    scroll_x: 0,
                    copy: None,
                },
            );
        }
        // The tab the step opened on stays the one in view.
        if let Some(kind) = active
            && let Some(index) = self.tabs.iter().position(|tab| tab.kind == kind)
        {
            self.active_tab = index;
        }
    }
}
