//! Opening, browsing and leaving the session list at the left of the chat.

use super::ctx::{SwitchCause, rebind_pi_session_for, show_welcome, switch_to_agent};
use super::dashboard::dispatch_exit_dashboard;
use super::session::lifecycle::{abandon_unused_home_session, dispatch_new_session};
use super::session::load::dispatch_load_session;
use crate::app::actions::Effect;
use crate::app::agent::AgentId;
use crate::app::app_view::{ActiveView, AppView};
use crate::views::agent::ActivePane;
use crate::views::dashboard::DashboardRowId;
use crate::views::session_sidebar::{Origin, SidebarAction};

/// The global key: open the list with the keyboard, take the keyboard back from the chat, or close it.
pub(super) fn dispatch_toggle_session_sidebar(app: &mut AppView) -> Vec<Effect> {
    if !app.session_sidebar_available() {
        return vec![];
    }
    let mut effects = Vec::new();
    if matches!(app.active_view, ActiveView::AgentDashboard) {
        effects.extend(dispatch_exit_dashboard(app));
    } else if app.session_sidebar.open && app.session_sidebar.focused {
        effects.extend(release(app));
        app.session_sidebar.open = false;
        effects.push(Effect::PersistSessionSidebar { open: false });
        return effects;
    }
    if !app.session_sidebar.open {
        app.session_sidebar.open = true;
        app.session_sidebar.poll_at = None;
        effects.push(Effect::PersistSessionSidebar { open: true });
    }
    let agent = app.active_view.agent_id();
    app.session_sidebar.origin = Some(Origin {
        view: app.active_view,
        overlay: agent.is_some()
            && app.dashboard.as_ref().and_then(|d| d.attached_agent) == agent,
    });
    // Newest first once more; the order then holds while the list has the keyboard.
    app.refresh_session_sidebar(true);
    app.session_sidebar.focused = true;
    app.session_sidebar.select_agent(agent);
    effects
}

pub(super) fn dispatch_session_sidebar(app: &mut AppView, action: SidebarAction) -> Vec<Effect> {
    match action {
        SidebarAction::Load => show_selected(app),
        // Enter or a click on "12 more" stays in the list.
        SidebarAction::Open if app.session_sidebar.toggle_more() => vec![],
        SidebarAction::Open if app.session_sidebar.selected().is_none() => new_agent(app),
        SidebarAction::Open => {
            let mut effects = show_selected(app);
            effects.extend(release(app));
            focus_composer(app);
            effects
        }
        SidebarAction::Back => back(app),
    }
}

/// Show the chat under the cursor, loading it when it is only saved. Its replay arrives on its own afterwards.
fn show_selected(app: &mut AppView) -> Vec<Effect> {
    app.session_sidebar.load_at = None;
    let Some(item) = app.session_sidebar.selected().cloned() else {
        return vec![];
    };
    let effects = match item.id {
        DashboardRowId::TopLevel(id) => {
            if app.active_view == ActiveView::Agent(id) || !app.agents.contains_key(&id) {
                return vec![];
            }
            leave_current(app);
            switch(app, id)
        }
        DashboardRowId::Roster { session_id } | DashboardRowId::Workspace { session_id } => {
            leave_current(app);
            let has_cwd = !item.conversation && !item.cwd.as_os_str().is_empty();
            keep_empty_home(app, |app| {
                dispatch_load_session(
                    app,
                    session_id,
                    has_cwd.then_some(item.cwd),
                    item.conversation,
                )
            })
        }
    };
    app.refresh_session_sidebar(true);
    effects
}

/// Before another chat replaces the current one: Esc in the new one must not open the dashboard,
/// and the welcome screen's unused session must survive until the user settles somewhere.
fn leave_current(app: &mut AppView) {
    if let Some(dashboard) = app.dashboard.as_mut() {
        dashboard.restore_peek_viewport(&mut app.agents);
        dashboard.close_popup();
    }
    if matches!(app.active_view, ActiveView::Welcome)
        && let Some(home) = app.home_session_agent.take()
    {
        app.session_sidebar.held_home = Some(home);
    }
}

fn switch(app: &mut AppView, id: AgentId) -> Vec<Effect> {
    keep_empty_home(app, |app| {
        switch_to_agent(app, id, SwitchCause::Picker);
        rebind_pi_session_for(app, id)
    })
}

/// Loading a session deletes the empty one the pager started with. Browsing must not: it may be where Esc returns to.
fn keep_empty_home(
    app: &mut AppView,
    show: impl FnOnce(&mut AppView) -> Vec<Effect>,
) -> Vec<Effect> {
    let home = app.optimistic_home_husk.take();
    let effects = show(app);
    app.optimistic_home_husk = home.filter(|id| app.agents.contains_key(id));
    effects
}

/// Give the keyboard to the chat on screen. The list stays open.
pub(in crate::app) fn release(app: &mut AppView) -> Vec<Effect> {
    app.session_sidebar.focused = false;
    app.session_sidebar.load_at = None;
    if let Some(origin) = app.session_sidebar.origin.take()
        && origin.overlay
        && origin.view == app.active_view
        && let Some(dashboard) = app.dashboard.as_mut()
    {
        dashboard.attached_agent = origin.view.agent_id();
    }
    let Some(home) = app.session_sidebar.held_home.take() else {
        return vec![];
    };
    if app.home_session_agent.is_some() || !app.agents.contains_key(&home) {
        return vec![];
    }
    app.home_session_agent = Some(home);
    if matches!(app.active_view, ActiveView::Welcome) {
        return vec![];
    }
    abandon_unused_home_session(app)
}

/// What the user types next is a message to the chat they opened, whichever part of it had the keyboard last.
fn focus_composer(app: &mut AppView) {
    match app.active_view {
        ActiveView::Agent(id) => {
            if let Some(agent) = app.agents.get_mut(&id) {
                agent.close_subagent_fullscreen();
                agent.set_active_pane(ActivePane::Prompt, false);
            }
        }
        ActiveView::Welcome => app.welcome_prompt_focused = true,
        ActiveView::AgentDashboard => {}
    }
}

/// Return to the chat the list was opened from.
fn back(app: &mut AppView) -> Vec<Effect> {
    let mut effects = Vec::new();
    match app.session_sidebar.origin.map(|origin| origin.view) {
        Some(ActiveView::Agent(id)) if app.active_view != ActiveView::Agent(id) => {
            effects.extend(switch(app, id));
        }
        Some(ActiveView::Welcome) if app.active_view != ActiveView::Welcome => show_welcome(app),
        _ => {}
    }
    effects.extend(release(app));
    app.refresh_session_sidebar(true);
    effects
}

fn new_agent(app: &mut AppView) -> Vec<Effect> {
    let mut effects = release(app);
    // For Pi, a new session replaces the open one unless this is set, and its unsent text would go with it.
    let keep = std::mem::replace(&mut app.current_ui.pi_keep_multi_agent, true);
    effects.extend(dispatch_new_session(app));
    app.current_ui.pi_keep_multi_agent = keep;
    focus_composer(app);
    app.refresh_session_sidebar(true);
    effects
}
