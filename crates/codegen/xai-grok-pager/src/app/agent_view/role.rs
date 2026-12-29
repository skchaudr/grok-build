//! What an [`AgentView`] is: the root of its session, or a child mirrored from a subagent.
//! The role is set once, by [`AgentView::insert_subagent_view`]; every child-specific read site
//! derives its answer from it here instead of keeping a second flag that could drift.

use crate::app::agent_view::AgentView;
use agent_client_protocol as acp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AgentRole {
    Root,
    Child(ChildLink),
}

/// How a child view relates to the session that spawned it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChildLink {
    /// The parent session id from the wire; the only session a message to this child may be sent on.
    parent_session_id: acp::SessionId,
    messaging: ChildMessaging,
}

impl ChildLink {
    /// A child with no `agentAddress` on the wire (replayed spawn, workflow child): nothing can be sent to it.
    pub(crate) fn unaddressable(parent_session_id: acp::SessionId) -> Self {
        Self {
            parent_session_id,
            messaging: ChildMessaging::Unaddressable,
        }
    }

    /// A Pi-backed persistent child session. Prompts are sent directly to the
    /// child's ACP session while lifecycle ownership remains with the parent.
    pub(crate) fn persistent(parent_session_id: acp::SessionId) -> Self {
        Self {
            parent_session_id,
            messaging: ChildMessaging::PersistentSession,
        }
    }

    /// The link for a child just spawned under `host`. `agent_address` is the live spawn's wire address.
    pub(crate) fn for_spawn(
        host: ChildHost,
        parent_session_id: acp::SessionId,
        agent_address: Option<String>,
        in_workflow: bool,
    ) -> Self {
        let messaging = match (host, agent_address) {
            (ChildHost::Pi, _) => ChildMessaging::PersistentSession,
            // Any non-Pi agent (including a future Claude adapter) that gives its child an address
            // takes messages for it, whatever process it runs in.
            (_, Some(address)) => ChildMessaging::Address(address),
            // Without an address, Claude's adapter only accepts prompts on root sessions.
            (ChildHost::Claude, None) => ChildMessaging::Refused(CLAUDE_CHILD_NOTICE),
            (ChildHost::Grok | ChildHost::Other, None) if in_workflow => {
                ChildMessaging::Refused(WORKFLOW_CHILD_NOTICE)
            }
            (ChildHost::Other, None) => ChildMessaging::Refused(OTHER_CHILD_NOTICE),
            (ChildHost::Grok, None) => ChildMessaging::Unaddressable,
        };
        Self {
            parent_session_id,
            messaging,
        }
    }

    /// The link for a child that `owner`, itself a child view, spawned: both run under the same host.
    /// A non-workflow refusal passes down only while the nested child has no `agent_address` of its own.
    pub(crate) fn for_nested_spawn(
        owner: &AgentView,
        agent_address: Option<String>,
        in_workflow: bool,
    ) -> Self {
        let parent_session_id = owner
            .session
            .session_id
            .clone()
            .unwrap_or_else(|| acp::SessionId::new("parent"));
        match owner.child_link().map(|link| &link.messaging) {
            Some(ChildMessaging::PersistentSession) => Self::persistent(parent_session_id),
            // Keep propagating the host refusal unless this nested child brought its own address.
            Some(ChildMessaging::Refused(notice))
                if *notice != WORKFLOW_CHILD_NOTICE && agent_address.is_none() =>
            Self {
                parent_session_id,
                messaging: ChildMessaging::Refused(*notice),
            },
            _ => Self::for_spawn(
                ChildHost::Grok,
                parent_session_id,
                agent_address,
                in_workflow,
            ),
        }
    }

    pub(crate) fn parent_session_id(&self) -> &acp::SessionId {
        &self.parent_session_id
    }

    /// Where a message to this child goes; `None` when it can take none.
    pub(crate) fn message_route(&self) -> Option<ChildMessageRoute> {
        match &self.messaging {
            ChildMessaging::Unaddressable | ChildMessaging::Refused(_) => None,
            ChildMessaging::PersistentSession => Some(ChildMessageRoute::ChildSession),
            ChildMessaging::Address(address) => Some(ChildMessageRoute::Address {
                parent_session_id: self.parent_session_id.clone(),
                address: address.clone(),
            }),
        }
    }
}

const CLAUDE_CHILD_NOTICE: &str =
    "Claude takes no messages for a subagent. F6 lists every running agent you can message.";
const WORKFLOW_CHILD_NOTICE: &str = "This agent cannot take messages: a workflow runs it";
const OTHER_CHILD_NOTICE: &str =
    "This agent takes no messages. F6 lists every running agent you can message.";

/// Which agent runs the child, which decides how it can be messaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChildHost {
    Grok,
    Pi,
    Claude,
    Other,
}

/// How a message reaches a child.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChildMessageRoute {
    /// `session/prompt` on the child's own session (Pi).
    ChildSession,
    /// `x.ai/subagent/message` on the parent session, naming the child by its live address.
    Address {
        parent_session_id: acp::SessionId,
        address: String,
    },
}

/// Whether the pager can address the child at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChildMessaging {
    Unaddressable,
    /// Nothing can be sent, and the view says so in one line where the composer would be.
    Refused(&'static str),
    PersistentSession,
    /// The live `agentAddress` the shell gave this child at spawn.
    Address(String),
}

/// Which chrome the view paints: its own session's, or the framed takeover a parent draws around a child.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewSurface {
    Root,
    ChildTakeover,
}

/// Where the composer's text would go, which decides whether it renders at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ComposerRoute {
    RootSession,
    /// The child itself, over its [`ChildMessageRoute`].
    ChildSession,
    /// No route exists, so the composer gets zero rows and can't take focus.
    Hidden,
}

impl AgentView {
    /// `None` for the root of a session.
    pub(crate) fn child_link(&self) -> Option<&ChildLink> {
        match &self.role {
            AgentRole::Root => None,
            AgentRole::Child(link) => Some(link),
        }
    }

    pub(crate) fn surface(&self) -> ViewSurface {
        match &self.role {
            AgentRole::Root => ViewSurface::Root,
            AgentRole::Child(_) => ViewSurface::ChildTakeover,
        }
    }

    pub(crate) fn composer_route(&self) -> ComposerRoute {
        if self.trace_return.is_some() {
            return ComposerRoute::Hidden;
        }
        match &self.role {
            AgentRole::Root => ComposerRoute::RootSession,
            AgentRole::Child(link) if link.message_route().is_some() => ComposerRoute::ChildSession,
            AgentRole::Child(_) => ComposerRoute::Hidden,
        }
    }

    /// The line a child view shows in place of a composer when its agent takes no messages.
    pub(crate) fn no_messages_notice(&self) -> Option<&'static str> {
        match &self.role {
            AgentRole::Child(ChildLink {
                messaging: ChildMessaging::Refused(notice),
                ..
            }) => Some(*notice),
            _ => None,
        }
    }

    /// A woken child is spawned again with a fresh address; a spawn without one keeps the route it had.
    pub(crate) fn refresh_child_link(&mut self, link: ChildLink) {
        if link.message_route().is_some() {
            self.role = AgentRole::Child(link);
        }
    }
}

#[cfg(test)]
#[path = "role_tests.rs"]
mod tests;
