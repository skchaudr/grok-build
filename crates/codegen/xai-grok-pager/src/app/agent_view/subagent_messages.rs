//! Messages typed into a subagent's own view: the composer's keys, the message on its way, and the rows
//! waiting above the composer.
//!
//! The draft stays in the composer until the agent answers. An accepted message clears it (unless it was
//! edited meanwhile); a refused one leaves a row in the transcript saying why and keeps the text.
//! Grok's own agent reports its waiting messages itself. Pi does not, so for Pi the view keeps the rows:
//! one is added when a message is sent and leaves when the agent reads it back.

use super::key_owner::KeyOwner;
use super::{AgentPane, AgentView, ChildMessageRoute, ComposerRoute, PromptInputMode, PromptMode};
use crate::actions::{ActionId, ActionRegistry, When};
use crate::app::actions::Action;
use crate::app::app_view::InputOutcome;
use crate::app::prompt_queue::QueueEntryWire;
use crate::key;
use crate::scrollback::block::RenderBlock;
use crate::views::shortcuts_bar::HintItem;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind};

const TEXT_ONLY_NOTICE: &str = "Subagents take text only. Remove the image to send.";
const UNCONFIRMED_NOTICE: &str =
    "Couldn't confirm the message arrived. Check the conversation before sending it again.";
const FINISHED_FIRST_REASON: &str = "the agent finished before reading it";
/// Marks the rows this view keeps for Pi, so they are never confused with rows an agent reported.
const LOCAL_ROW_PREFIX: &str = "child-message-";
const PERSON_SENDER: &str = "You";

/// The one message a child view may have on its way.
#[derive(Debug, Default)]
pub(crate) struct ChildMessageState {
    in_flight: Option<InFlight>,
}

#[derive(Debug)]
struct InFlight {
    id: String,
    /// The composer's text when it was sent; an edit since then keeps the composer as it is.
    draft: String,
    steer: bool,
    was_running: bool,
}

/// What the agent answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildMessageOutcome {
    Accepted,
    /// Delivered, and it waits until the agent's current task ends.
    Queued,
    /// Nothing was delivered, and this is why.
    Refused(String),
    /// It may or may not have arrived.
    Unconfirmed,
}

/// Who sent a waiting message in a subagent's queue; `None` for a row that is not a message.
pub(crate) fn sender_label(row: &QueueEntryWire) -> Option<&str> {
    (row.kind == "parent_agent_message"
        || row.id.starts_with(LOCAL_ROW_PREFIX)
        || row.owner.as_deref() == Some(PERSON_SENDER))
    .then(|| row.owner.as_deref().unwrap_or("Parent session"))
}

/// Native Grok marks a waiting message typed by the person with `sender: {"kind": "person"}`, which the shared
/// row type does not carry. Name those rows, so the list tells them from the parent's own.
pub(crate) fn name_person_rows(rows: &mut [QueueEntryWire], broadcast: &str) {
    let Ok(raw) = serde_json::from_str::<serde_json::Value>(broadcast) else {
        return;
    };
    let Some(entries) = raw["entries"].as_array() else {
        return;
    };
    for entry in entries {
        if entry["sender"]["kind"].as_str() == Some("person")
            && let Some(row) = rows
                .iter_mut()
                .find(|row| Some(row.id.as_str()) == entry["id"].as_str())
        {
            row.owner = Some(PERSON_SENDER.to_owned());
        }
    }
}

impl AgentView {
    /// Keys for a child view's focused composer. `None` leaves the event to the normal composer path.
    pub(super) fn intercept_child_composer(
        &mut self,
        ev: &Event,
        registry: &ActionRegistry,
    ) -> Option<InputOutcome> {
        let Event::Key(key) = ev else {
            return None;
        };
        if key.kind == KeyEventKind::Release || !self.child_composer_owns_keys() {
            return None;
        }
        if key!(Esc).matches(key) {
            // The draft stays; Esc only hands the keys back to the transcript.
            self.set_active_pane(AgentPane::Scrollback, true);
            return Some(InputOutcome::Changed);
        }
        if let Some(outcome) = self.child_composer_send_key(key, registry) {
            return Some(outcome);
        }
        // `!` and `#` open a mode in the main composer. Here they are text.
        if self.prompt.text().is_empty() && (super::is_bang_key(key) || super::is_hash_key(key)) {
            let _ = self.prompt.handle_key(key);
            return Some(InputOutcome::Changed);
        }
        None
    }

    pub(super) fn child_composer_owns_keys(&self) -> bool {
        self.composer_route() == ComposerRoute::ChildSession
            && self.active_subagent.is_none()
            && self.active_pane == AgentPane::Prompt
            && self.prompt_mode == PromptMode::Normal
            && self.key_owner() == KeyOwner::Pane
            && !self.modal_owns_input()
            && !self.prompt.history_search.is_active()
    }

    fn child_composer_send_key(
        &mut self,
        key: &KeyEvent,
        registry: &ActionRegistry,
    ) -> Option<InputOutcome> {
        let action = registry.lookup(key, When::PromptFocused);
        let steer_key = action == Some(ActionId::InterjectPrompt);
        let toggle_multiline = action == Some(ActionId::ToggleMultiline);
        if !steer_key && !toggle_multiline && key.code != KeyCode::Enter {
            return None;
        }
        // Holding a key must not send twice.
        if key.kind == KeyEventKind::Repeat {
            return Some(InputOutcome::Changed);
        }
        if toggle_multiline {
            self.multiline_mode = !self.multiline_mode;
            return Some(InputOutcome::Changed);
        }
        if steer_key {
            return Some(self.compose_child_message(true));
        }
        let mod_enter = crate::input::is_mod_enter(key);
        if !mod_enter && self.prompt.try_element_interaction(key).is_some() {
            return Some(InputOutcome::Changed);
        }
        if mod_enter != self.multiline_mode {
            self.prompt.insert_replacing_selection("\n");
            return Some(InputOutcome::Changed);
        }
        Some(self.compose_child_message(crate::appearance::cache::load_follow_up_steer()))
    }

    /// Turn the draft into a send, leaving it in the composer until the agent answers.
    fn compose_child_message(&mut self, steer: bool) -> InputOutcome {
        if self.child_message.in_flight.is_some() {
            return InputOutcome::Changed;
        }
        if self.paste_probe_in_flight > 0 || !self.prompt.images.is_empty() {
            self.show_toast(TEXT_ONLY_NOTICE);
            return InputOutcome::Changed;
        }
        let Some(text) = self.prompt.try_send() else {
            return InputOutcome::Changed;
        };
        let command = text
            .split_whitespace()
            .next()
            .and_then(|word| word.strip_prefix('/'))
            .filter(|name| self.prompt.slash_controller.registry().is_builtin(name));
        if let Some(name) = command {
            let notice = format!("/{name} runs in the main session, not in a subagent");
            self.show_toast(&notice);
            return InputOutcome::Changed;
        }
        let Some(child_session_id) = self.session.session_id.clone() else {
            return InputOutcome::Changed;
        };
        InputOutcome::Action(Action::SendSubagentMessage {
            child_session_id,
            text,
            steer,
        })
    }

    /// The normal composer path also completes `/` and `@` and can hand back a plain send (a history pick).
    /// A subagent has neither menu, and its sends go to the subagent.
    pub(super) fn settle_child_composer(&mut self, outcome: InputOutcome) -> InputOutcome {
        self.prompt.slash_close();
        self.prompt.file_search.clear_context();
        self.prompt_input_mode = PromptInputMode::Normal;
        match outcome {
            InputOutcome::Action(Action::SendPrompt(text)) => {
                self.restore_child_draft(&text);
                self.compose_child_message(crate::appearance::cache::load_follow_up_steer())
            }
            InputOutcome::Action(Action::QueueFollowUp(text)) => {
                self.restore_child_draft(&text);
                self.compose_child_message(false)
            }
            other => other,
        }
    }

    /// A send that already emptied the composer puts its text back, so a refusal still keeps it.
    fn restore_child_draft(&mut self, text: &str) {
        if self.prompt.text().is_empty() {
            self.prompt.set_text(text);
        }
    }

    pub(crate) fn child_message_route(&self) -> Option<ChildMessageRoute> {
        self.child_link()?.message_route()
    }

    /// Note a message as sent, and list it above the composer when the agent will not report it itself.
    pub(crate) fn begin_child_message(
        &mut self,
        id: String,
        text: &str,
        steer: bool,
        was_running: bool,
        keeps_rows: bool,
    ) {
        if keeps_rows {
            self.shared_queue.push(QueueEntryWire {
                id: format!("{LOCAL_ROW_PREFIX}{id}"),
                version: 0,
                owner: Some(PERSON_SENDER.to_owned()),
                last_editor: None,
                kind: if steer { "steer" } else { "prompt" }.to_owned(),
                text: text.trim().to_owned(),
                combined_texts: None,
                position: self.shared_queue.len(),
            });
            self.sync_queue_pane();
        }
        self.child_message.in_flight = Some(InFlight {
            id,
            draft: text.to_owned(),
            steer,
            was_running,
        });
    }

    pub(crate) fn child_message_in_flight(&self) -> bool {
        self.child_message.in_flight.is_some()
    }

    /// Apply the agent's answer to message `id`. `label` names the subagent in the toast.
    pub(crate) fn finish_child_message(
        &mut self,
        id: &str,
        outcome: ChildMessageOutcome,
        label: &str,
    ) {
        let Some(sent) = self.child_message.in_flight.take_if(|sent| sent.id == id) else {
            return;
        };
        match outcome {
            ChildMessageOutcome::Accepted | ChildMessageOutcome::Queued => {
                if self.prompt.text() == sent.draft {
                    self.prompt.set_text("");
                    self.note_draft_consumed();
                }
                let history = sent.draft.trim();
                if !history.is_empty() {
                    self.record_prompt_in_history(history);
                }
                let steered = sent.steer && outcome != ChildMessageOutcome::Queued;
                let notice = match (sent.was_running, steered) {
                    (true, true) => format!("Steering {label}"),
                    (true, false) => format!("Queued for {label}"),
                    (false, _) => format!("Waking {label}"),
                };
                self.show_toast(&notice);
            }
            ChildMessageOutcome::Refused(reason) => {
                self.drop_local_row(&sent.id);
                self.refuse_child_message(&reason);
            }
            ChildMessageOutcome::Unconfirmed => {
                self.drop_local_row(&sent.id);
                self.scrollback
                    .push_block(RenderBlock::system(UNCONFIRMED_NOTICE));
            }
        }
    }

    /// The row a refused message leaves in the transcript. The composer keeps the text.
    pub(crate) fn refuse_child_message(&mut self, reason: &str) {
        self.scrollback
            .push_block(RenderBlock::system(format!("Message not sent: {reason}")));
    }

    fn drop_local_row(&mut self, id: &str) {
        let before = self.shared_queue.len();
        self.shared_queue
            .retain(|row| row.id.strip_prefix(LOCAL_ROW_PREFIX) != Some(id));
        if self.shared_queue.len() != before {
            self.sync_queue_pane();
        }
    }

    /// The agent echoed a user message: the matching row is no longer waiting.
    pub(crate) fn note_child_message_read(&mut self, text: &str) {
        let text = text.trim();
        if let Some(at) = self
            .shared_queue
            .iter()
            .position(|row| row.id.starts_with(LOCAL_ROW_PREFIX) && row.text == text)
        {
            self.shared_queue.remove(at);
            self.sync_queue_pane();
        }
    }

    /// The agent ended with messages still waiting. Say so, and give the text back when the composer is free.
    /// `true` when there were any.
    pub(crate) fn return_unread_child_messages(&mut self) -> bool {
        let mut unread = Vec::new();
        self.shared_queue.retain(|row| {
            let local = row.id.starts_with(LOCAL_ROW_PREFIX);
            if local {
                unread.push(row.text.clone());
            }
            !local
        });
        if unread.is_empty() {
            return false;
        }
        self.sync_queue_pane();
        for text in &unread {
            let first = text.lines().next().unwrap_or_default();
            self.scrollback.push_block(RenderBlock::system(format!(
                "Message not sent: {FINISHED_FIRST_REASON} \u{00b7} {first}"
            )));
        }
        if self.prompt.text().is_empty() {
            self.prompt.set_text(&unread.join("\n\n"));
        }
        true
    }

    /// The shortcuts bar for a focused child composer; `None` keeps the normal hints.
    pub(super) fn child_composer_hints(&self, registry: &ActionRegistry) -> Option<Vec<HintItem>> {
        if self.composer_route() != ComposerRoute::ChildSession
            || self.active_pane != AgentPane::Prompt
        {
            return None;
        }
        if self.child_message_in_flight() {
            return Some(vec![HintItem::new(key!(Enter), "sending...")]);
        }
        let steers = crate::appearance::cache::load_follow_up_steer();
        let mut hints = vec![HintItem::new(
            key!(Enter),
            match (self.multiline_mode, steers) {
                (true, _) => "newline",
                (false, true) => "steer",
                (false, false) => "queue",
            },
        )];
        if (self.multiline_mode || !steers)
            && let Some(def) = registry.find(ActionId::InterjectPrompt)
        {
            hints.push(HintItem::new(def.default_key, "steer"));
        }
        hints.push(HintItem::new(
            key!(Esc),
            if self.prompt.text().is_empty() {
                "back"
            } else {
                "transcript"
            },
        ));
        Some(hints)
    }
}
