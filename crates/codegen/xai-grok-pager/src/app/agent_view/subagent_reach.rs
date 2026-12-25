//! Getting to a running subagent from anywhere in the chat: the "still running" line, the count in the
//! header, and Down on an empty composer open the one that is running, or a short list when there are several.

use super::{AgentPane, AgentView, PromptInputMode, PromptMode};
use crate::app::subagent::{SubagentInfo, format_activity_label, subagent_display_label};
use crate::slash::command::ArgItem;
use crate::views::modal::{ActiveModal, ArgPickerSelection};
use crate::views::modal_window::ModalWindowState;
use crate::views::picker::PickerState;

/// The list's name, which picks its short form above the composer when it is drawn.
pub(crate) const RUNNING_SUBAGENTS_LIST: &str = "running-subagents";

impl AgentView {
    fn reachable_subagents(&self) -> impl Iterator<Item = &SubagentInfo> {
        self.subagent_sessions.values().filter(|info| {
            info.is_running()
                && info.attempt.workflow_run_id.is_none()
                && self.subagent_views.contains_key(info.child_session_id.as_ref())
        })
    }

    /// The composer has the keyboard and is empty, so Down is free to open a subagent.
    pub(super) fn down_is_free_in_prompt(&self) -> bool {
        self.active_pane == AgentPane::Prompt
            && self.prompt_mode == PromptMode::Normal
            && self.prompt_input_mode == PromptInputMode::Normal
            && self.prompt.text().is_empty()
            && !self.prompt.file_search_visible()
            && !self.is_minimal_mode()
    }

    /// Down would open a running subagent right now.
    pub(super) fn down_opens_subagent(&self) -> bool {
        self.down_is_free_in_prompt() && self.reachable_subagents().next().is_some()
    }

    /// Open the running subagent, or the list when there are several. `false` when none is running.
    pub(crate) fn reach_running_subagent(&mut self) -> bool {
        let mut running: Vec<&SubagentInfo> = self.reachable_subagents().collect();
        running.sort_by(|a, b| {
            a.attempt
                .started_at
                .cmp(&b.attempt.started_at)
                .then_with(|| a.child_session_id.cmp(&b.child_session_id))
        });
        let items: Vec<ArgItem> = running
            .iter()
            .map(|info| self.running_subagent_item(info))
            .collect();
        match items.as_slice() {
            [] => false,
            [only] => {
                self.open_subagent_fullscreen(only.insert_text.clone());
                true
            }
            _ => {
                self.active_modal = Some(ActiveModal::ArgPicker {
                    command: RUNNING_SUBAGENTS_LIST.to_owned(),
                    args_query: String::new(),
                    items: items.clone(),
                    original_items: items,
                    state: PickerState::default(),
                    previous_palette: None,
                    previous_settings: None,
                    selection: ArgPickerSelection::OpenSubagent,
                    window: ModalWindowState::new(),
                });
                true
            }
        }
    }

    fn running_subagent_item(&self, info: &SubagentInfo) -> ArgItem {
        let label = subagent_display_label(info);
        let elapsed = crate::util::format_duration(info.display_elapsed());
        let activity = self
            .subagent_views
            .get(info.child_session_id.as_ref())
            .and_then(|child| child.resolve_turn_activity())
            .map(|activity| format_activity_label(&activity));
        ArgItem {
            match_text: label.clone(),
            display: label,
            insert_text: info.child_session_id.to_string(),
            description: match activity {
                Some(activity) => format!("{activity} \u{b7} {elapsed}"),
                None => elapsed,
            },
        }
    }
}
