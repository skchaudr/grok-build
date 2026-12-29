//! [`AppView`]'s side of the session list at the left of the chat ([`crate::views::session_sidebar`]): when it shows,
//! the rows it is given, its keys and mouse, and its timers.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use super::actions::{Action, Effect};
use super::app_view::{ActiveView, AppView, InputOutcome, TickDemand};
use super::roster::RosterEntry;
use crate::actions::{ActionId, When};
use crate::key;
use crate::views::dashboard::row::{NEW_SESSION_LABEL, sanitize};
use crate::views::dashboard::{
    DashboardRowId, Filter, Grouping, RowState, build_rows_with_roster, render::cached_home,
    row::RowBadge, state::compact_cwd,
};
use crate::views::session_sidebar::{Item, ItemSource, SessionSidebar, SidebarAction, WIDTH};

/// Rows are rebuilt at most this often, however fast a chat streams.
const REBUILD_EVERY: Duration = Duration::from_millis(250);
/// How often the saved sessions are read again while the list shows.
const POLL_EVERY: Duration = Duration::from_secs(10);
/// An external agent reads its whole session store for each answer.
const EXTERNAL_POLL_EVERY: Duration = Duration::from_secs(30);
/// Time for a finished turn to reach the session store.
const STORE_SETTLE: Duration = Duration::from_secs(1);
const WHEEL_ROWS: isize = 2;

/// What became of an input event offered to the list.
pub(super) enum SidebarInput {
    /// Not the list's; the views handle it as usual.
    Pass,
    /// An app-wide key, for the handler of keys no view consumed.
    Global,
    Done(InputOutcome),
}

impl AppView {
    /// True when the active agent is showing a full-screen hub modal (Workflows/ACPX/Traces) that owns the whole screen.
    fn fullscreen_hub_modal_open(&self) -> bool {
        use crate::views::modal::ActiveModal;
        self.active_view
            .agent_id()
            .and_then(|id| self.agents.get(&id))
            .is_some_and(|agent| {
                matches!(
                    agent.active_modal,
                    Some(
                        ActiveModal::Workbench { .. }
                            | ActiveModal::Acpx { .. }
                            | ActiveModal::Traces { .. }
                    )
                )
            })
    }

    /// This process can show the list at all; `/traces` and `acpx` own their whole screen.
    pub(crate) fn session_sidebar_available(&self) -> bool {
        !self.screen_mode.is_minimal()
            && !super::standalone_traces::is_standalone()
            && !super::acpx_boot_hold()
            && !self.fullscreen_hub_modal_open()
            && self.session_startup_allowed()
    }

    pub(crate) fn session_sidebar_visible(&self) -> bool {
        self.session_sidebar.open
            && !matches!(self.active_view, ActiveView::AgentDashboard)
            && !self.gboom_active()
            && self.session_sidebar_available()
    }

    /// Columns the list takes from the chat on a terminal `cols` wide.
    pub(crate) fn session_sidebar_width(&self, cols: u16) -> u16 {
        if self.session_sidebar_visible() && SessionSidebar::fits_beside_chat(cols) {
            WIDTH
        } else {
            0
        }
    }

    /// Rebuild the rows, at most every [`REBUILD_EVERY`] unless `force`. True when the list must be drawn again.
    pub(crate) fn refresh_session_sidebar(&mut self, force: bool) -> bool {
        if !self.session_sidebar_visible() {
            if self.session_sidebar.focused {
                let effects = super::dispatch::session_sidebar::release(self);
                self.pending_effects.extend(effects);
            }
            return false;
        }
        let now = Instant::now();
        if !force
            && let Some(built) = self.session_sidebar.built_at
            && now < built + REBUILD_EVERY
        {
            self.session_sidebar.recheck_at = Some(built + REBUILD_EVERY);
            return false;
        }
        self.session_sidebar.built_at = Some(now);
        self.session_sidebar.recheck_at = None;
        let items = self.session_sidebar_items();
        let (changed, stopped) = self.session_sidebar.set_items(items);
        if stopped {
            let due = now + STORE_SETTLE;
            let sooner = self.session_sidebar.poll_at.is_none_or(|at| at < due);
            if !sooner {
                self.session_sidebar.poll_at = Some(due);
            }
        }
        changed
    }

    /// Resolve a non-blank project label for a sidebar row, falling back to the agent's path or `"No folder"`.
    fn session_sidebar_project(&self, id: &DashboardRowId, cwd: &std::path::Path) -> String {
        let home = cached_home();
        if let Some(project) = self
            .session_sidebar
            .projects
            .get(cwd)
            .filter(|project| !project.trim().is_empty())
        {
            return project.clone();
        }
        let compact = compact_cwd(cwd, home);
        if !compact.trim().is_empty() {
            return compact;
        }
        if let DashboardRowId::TopLevel(agent_id) = id
            && let Some(agent) = self.agents.get(agent_id)
        {
            let fallback = compact_cwd(agent.location_path(), home);
            if !fallback.trim().is_empty() {
                return fallback;
            }
        }
        "No folder".to_owned()
    }

    /// Every open session and every saved one, as the dashboard describes them.
    fn session_sidebar_items(&self) -> Vec<Item> {
        let sidebar = &self.session_sidebar;
        let merged: Vec<RosterEntry>;
        let roster = if self.leader_mode {
            // The leader knows which sessions run elsewhere; rows it makes up for remote claims cannot be opened.
            let mut all: Vec<RosterEntry> = self
                .leader_roster
                .iter()
                .filter(|entry| entry.session_kind.is_none())
                .cloned()
                .collect();
            let led: BTreeSet<String> = all.iter().map(|entry| entry.session_id.clone()).collect();
            all.extend(
                sidebar
                    .roster
                    .iter()
                    .filter(|entry| !led.contains(&entry.session_id))
                    .cloned(),
            );
            merged = all;
            merged.as_slice()
        } else {
            sidebar.roster.as_slice()
        };
        let saved: HashMap<&str, &RosterEntry> = roster
            .iter()
            .map(|entry| (entry.session_id.as_str(), entry))
            .collect();
        let origin = sidebar.origin.and_then(|origin| origin.view.agent_id());

        // The dashboard hides empty sessions. Keep the ones that matter here: on screen, still loading, or holding a draft.
        let kept: BTreeSet<DashboardRowId> = self
            .agents
            .iter()
            .filter(|(id, agent)| {
                let on_screen = self.active_view == ActiveView::Agent(**id) || origin == Some(**id);
                let hidden = self.home_session_agent == Some(**id)
                    || sidebar.held_home == Some(**id)
                    || self.welcome_prewarm_agent == Some(**id);
                let is_saved = agent
                    .session
                    .session_id
                    .as_ref()
                    .is_some_and(|session| saved.contains_key(&*session.0));
                on_screen
                    || (!hidden
                        && (is_saved
                            || agent.session.loading_replay
                            || !agent.prompt.is_effectively_empty()))
            })
            .map(|(id, _)| DashboardRowId::TopLevel(*id))
            .collect();

        let home = cached_home();
        let mut items: Vec<Item> = build_rows_with_roster(
            &self.agents,
            &kept,
            &[],
            Grouping::State,
            &Filter::None,
            home,
            roster,
        )
        .into_iter()
        .map(|row| {
            let entry = row
                .session_id
                .as_deref()
                .and_then(|session| saved.get(session).copied());
            let mut name = row.label;
            let changed = row.last_change_at;
            if let Some(entry) = entry {
                // Until its replay arrives, a session being loaded has no title of its own.
                if name.starts_with(NEW_SESSION_LABEL)
                    && let Some(title) = entry.title.as_deref().map(str::trim)
                    && !title.is_empty()
                {
                    name = sanitize(title);
                }
            }
            let age = match crate::util::format_time_ago(changed.elapsed().unwrap_or_default()) {
                age if age == "just now" => "now".to_owned(),
                age => age,
            };
            // Opening a saved session reads it in, which looks like work until it is done.
            let reading = match row.id {
                DashboardRowId::TopLevel(id) => self.agents.get(&id).is_some_and(|agent| {
                    agent.session.loading_replay || agent.saved_change_at.is_some()
                }),
                _ => false,
            };
            let live = matches!(row.state, RowState::Working | RowState::NeedsInput);
            let background = !live
                && row.badges.iter().any(|badge| {
                    matches!(
                        badge,
                        RowBadge::Subagents(_)
                            | RowBadge::Tasks(_)
                            | RowBadge::Watchers(_)
                            | RowBadge::Workflows(_)
                    )
                });
            let project = self.session_sidebar_project(&row.id, &row.cwd);
            let peer_info = row
                .session_id
                .as_deref()
                .and_then(|sid| self.peer_route_and_agent(sid));
            let source = match &peer_info {
                Some((true, _)) => ItemSource::ExternalReadOnly,
                Some((false, _)) => ItemSource::PeerWindow,
                None => ItemSource::Local,
            };
            let agent_kind = if let Some((_, agent)) = peer_info {
                agent
            } else {
                infer_agent_kind(
                    entry.and_then(|e| e.model_id.as_deref()),
                    self.external_agent
                        .then(|| self.agent_label(None))
                        .flatten(),
                )
            };
            Item {
                id: row.id,
                session: row.session_id,
                name,
                state: row.state,
                changed,
                age,
                project,
                cwd: row.cwd,
                conversation: entry.is_some_and(|entry| entry.origin.kind == "conversation"),
                running: live && !reading,
                background,
                source,
                agent_kind,
            }
        })
        // Hide stale throwaway subdirectories under /tmp, /private/tmp, or /var/folders unless
        // currently open, live/running, or matching this window's cwd.
        .filter(|item| {
            let is_temp_subdir = item
                .cwd
                .to_str()
                .is_some_and(|p| {
                    p.starts_with("/tmp/")
                        || p.starts_with("/private/tmp/")
                        || p.starts_with("/var/folders/")
                });
            if !is_temp_subdir {
                return true;
            }
            let is_open = matches!(&self.active_view, ActiveView::Agent(id) if item.id == DashboardRowId::TopLevel(*id));
            is_open || item.running || item.background || item.cwd == self.cwd
        })
        .collect();

        if let ActiveView::Agent(id) = &self.active_view
            && self.home_session_agent != Some(*id)
            && let Some(agent) = self.agents.get(id)
            && !items
                .iter()
                .any(|item| item.id == DashboardRowId::TopLevel(*id))
        {
            let row_id = DashboardRowId::TopLevel(*id);
            let cwd = agent.location_path().to_path_buf();
            let project = self.session_sidebar_project(&row_id, &cwd);
            items.push(Item {
                id: row_id,
                session: agent
                    .session
                    .session_id
                    .as_ref()
                    .map(|session| String::from(&*session.0)),
                name: NEW_SESSION_LABEL.to_owned(),
                state: RowState::Idle,
                changed: std::time::SystemTime::now(),
                age: "now".to_owned(),
                project,
                cwd,
                conversation: false,
                running: false,
                background: false,
                source: ItemSource::Local,
                agent_kind: infer_agent_kind(
                    None,
                    self.external_agent
                        .then(|| self.agent_label(Some(*id)))
                        .flatten(),
                ),
            });
        }

        self.place_peer_rows(items)
    }

    /// Look up, off the event loop, which main repository each new session directory belongs to.
    pub(crate) fn resolve_session_sidebar_projects(&mut self) -> Vec<Effect> {
        let home = cached_home();
        let cwds: BTreeSet<PathBuf> = self
            .session_sidebar
            .roster
            .iter()
            .chain(self.leader_roster.iter())
            .map(|entry| PathBuf::from(&entry.cwd))
            .chain(
                self.agents
                    .values()
                    .map(|agent| agent.location_path().to_path_buf()),
            )
            .filter(|cwd| !self.session_sidebar.projects.contains_key(cwd))
            .collect();
        if cwds.is_empty() {
            return vec![];
        }
        for cwd in &cwds {
            let project = compact_cwd(cwd, home);
            self.session_sidebar.projects.insert(cwd.clone(), project);
        }
        vec![Effect::ResolveSidebarProjects {
            cwds: cwds.into_iter().collect(),
        }]
    }

    /// Take the saved sessions of every project.
    pub(crate) fn set_session_sidebar_roster(&mut self, sessions: Vec<RosterEntry>) -> Vec<Effect> {
        if sessions.is_empty() {
            if !self.session_sidebar.roster.is_empty() && self.session_sidebar.empty_answers == 0 {
                self.session_sidebar.empty_answers = 1;
                return vec![];
            }
        } else {
            self.session_sidebar.empty_answers = 0;
        }
        let sessions = self.with_peers(sessions);
        self.session_sidebar.roster = sessions;
        self.session_sidebar.loaded = true;
        self.refresh_session_sidebar(true);
        self.resolve_session_sidebar_projects()
    }

    /// When the event loop must call [`Self::wake_session_sidebar`] next.
    pub(crate) fn session_sidebar_deadline(&self) -> Option<Instant> {
        if !self.session_sidebar_visible() {
            return None;
        }
        let sidebar = &self.session_sidebar;
        let poll = sidebar.poll_at.unwrap_or_else(Instant::now);
        [Some(poll), sidebar.recheck_at, sidebar.preview_at]
            .into_iter()
            .flatten()
            .min()
    }

    /// Read the saved sessions again when that is due, and fire debounced sidebar previews.
    pub(crate) fn wake_session_sidebar(&mut self) -> Vec<Effect> {
        if !self.session_sidebar_visible() {
            return vec![];
        }
        let now = Instant::now();
        let mut effects = Vec::new();
        if self.session_sidebar.preview_at.is_some_and(|at| at <= now) {
            self.session_sidebar.preview_at = None;
            if self.session_sidebar.focused {
                effects.extend(super::dispatch::session_sidebar::preview_ready(self));
            }
        }
        if self.session_sidebar.poll_at.is_none_or(|at| at <= now) {
            let every = if self.external_agent {
                EXTERNAL_POLL_EVERY
            } else {
                POLL_EVERY
            };
            self.session_sidebar.poll_at = Some(now + every);
            effects.extend(self.fetch_session_sidebar_sessions());
            effects.extend(self.resolve_session_sidebar_projects());
        }
        effects
    }

    /// Bring the rows up to date before switching to the session beside the open one, also while the list is closed.
    /// Saved sessions that were never fetched are asked for here, and are there for the next press.
    pub(super) fn prepare_session_switch(&mut self) -> Vec<Effect> {
        if self.session_sidebar_visible() {
            self.refresh_session_sidebar(true);
            return vec![];
        }
        let items = self.session_sidebar_items();
        self.session_sidebar.set_items(items);
        if self.session_sidebar.loaded {
            return vec![];
        }
        self.fetch_session_sidebar_sessions()
    }

    fn fetch_session_sidebar_sessions(&mut self) -> Vec<Effect> {
        // Pi projects its own catalog, as for the dashboard and `/resume`.
        if self.external_agent
            && crate::slash::external_common::is_pi_label(self.agent_label(None))
        {
            self.session_sidebar.catalog_asked = true;
            return vec![Effect::FetchExternalSessionCatalog {
                cwd: self.cwd.clone(),
                all: true,
                use_psm_index: self.current_ui.psm_resume_index,
            }];
        }
        let mut effects = vec![Effect::FetchSidebarSessions];
        if self.leader_mode {
            effects.push(Effect::FetchRoster);
        }
        effects
    }

    /// Advance the running marks; true when the list must be drawn again.
    pub(super) fn tick_session_sidebar(&mut self) -> bool {
        self.session_sidebar_visible() && self.session_sidebar.advance_spinner()
    }

    pub(super) fn session_sidebar_tick_demand(&self) -> TickDemand {
        if self.session_sidebar.open
            && self.session_sidebar.has_working()
            && self.session_sidebar_visible()
        {
            TickDemand::Slow
        } else {
            TickDemand::None
        }
    }

    /// Offer an event to the list before the views see it.
    pub(super) fn session_sidebar_input(&mut self, ev: &Event) -> SidebarInput {
        // These cover the app and own its input.
        if self.import_claude_modal.is_some()
            || self.tutorial.is_some()
            || self.new_worktree_dialog.is_some()
            || self.omp_shell_install_modal.is_some()
            || self.welcome_doc_viewer.is_some()
            || self.gboom_active()
        {
            return SidebarInput::Pass;
        }
        if let Event::Key(key) = ev
            && key.kind != KeyEventKind::Release
            && self.registry.matches_id(ActionId::ToggleSessionSidebar, key)
            && self.session_sidebar_available()
        {
            self.pending_action = None;
            // A held key toggles once.
            return SidebarInput::Done(if key.kind == KeyEventKind::Press {
                InputOutcome::Action(Action::ToggleSessionSidebar)
            } else {
                InputOutcome::Unchanged
            });
        }
        if !self.session_sidebar_visible() {
            return SidebarInput::Pass;
        }
        match ev {
            Event::Mouse(mouse) => self.session_sidebar_mouse(mouse),
            Event::Key(key)
                if self.session_sidebar.focused && key.kind != KeyEventKind::Release =>
            {
                self.session_sidebar_key(key)
            }
            // The composer it would land in does not have the keyboard.
            Event::Paste(_) if self.session_sidebar.focused => {
                SidebarInput::Done(InputOutcome::Unchanged)
            }
            _ => SidebarInput::Pass,
        }
    }

    fn session_sidebar_key(&mut self, key: &KeyEvent) -> SidebarInput {
        // Second press of a key that asked to be pressed again.
        if let Some(pending) = self.pending_action.take()
            && !pending.expired()
            && pending.shortcut.matches(key)
        {
            self.leave_session_sidebar_for(&pending.action);
            return SidebarInput::Done(InputOutcome::Action(pending.action));
        }
        if key!('g', CONTROL).matches(key) {
            self.session_sidebar.cycle_mode();
            return SidebarInput::Done(InputOutcome::Changed);
        }
        let page = self.session_sidebar.page();
        let plain = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
        let delta = match key.code {
            KeyCode::Enter if plain => {
                return SidebarInput::Done(InputOutcome::Action(Action::SessionSidebar(
                    SidebarAction::Open,
                )));
            }
            KeyCode::Right | KeyCode::Char('l') if plain => {
                if self.session_sidebar.more_hint().is_some() && self.session_sidebar.unfold(true) {
                    return SidebarInput::Done(InputOutcome::Changed);
                }
                let action = if self.session_sidebar.selected().is_some() {
                    SidebarAction::Open
                } else {
                    SidebarAction::Back
                };
                return SidebarInput::Done(InputOutcome::Action(Action::SessionSidebar(action)));
            }
            KeyCode::Esc if plain => {
                return SidebarInput::Done(InputOutcome::Action(Action::SessionSidebar(
                    SidebarAction::Back,
                )));
            }
            KeyCode::Char('/') if plain => {
                return SidebarInput::Done(InputOutcome::Action(Action::SessionSidebar(
                    SidebarAction::Search,
                )));
            }
            KeyCode::Char(' ') if plain => {
                let changed = self.session_sidebar.toggle_project_fold();
                return SidebarInput::Done(if changed {
                    InputOutcome::Changed
                } else {
                    InputOutcome::Unchanged
                });
            }
            KeyCode::Left | KeyCode::Char('h') if plain => {
                let changed = self.session_sidebar.unfold(false);
                return SidebarInput::Done(if changed {
                    InputOutcome::Changed
                } else {
                    InputOutcome::Unchanged
                });
            }
            KeyCode::Up | KeyCode::Char('k') if plain => -1,
            KeyCode::Down | KeyCode::Char('j') if plain => 1,
            KeyCode::PageUp if plain => -page,
            KeyCode::PageDown if plain => page,
            KeyCode::Home | KeyCode::Char('g') if plain => -isize::MAX,
            KeyCode::End | KeyCode::Char('G') if plain => isize::MAX,
            _ => {
                let global = self.registry.lookup(key, When::Always).is_some()
                    || key!('c', CONTROL).matches(key)
                    || key!('d', CONTROL).matches(key);
                return if global {
                    SidebarInput::Global
                } else {
                    SidebarInput::Done(InputOutcome::Unchanged)
                };
            }
        };
        self.session_sidebar.step(delta);
        if self.session_sidebar.selected().is_some() {
            SidebarInput::Done(InputOutcome::Action(Action::SessionSidebar(
                SidebarAction::Preview,
            )))
        } else {
            self.session_sidebar.preview_at = None;
            SidebarInput::Done(InputOutcome::Changed)
        }
    }

    fn session_sidebar_mouse(&mut self, mouse: &MouseEvent) -> SidebarInput {
        let on_list = self.session_sidebar.contains(mouse.column, mouse.row);
        match mouse.kind {
            MouseEventKind::Moved if on_list => {
                let hit = self.session_sidebar.hit(mouse.row);
                let changed = self.session_sidebar.set_hovered(hit);
                if self.session_sidebar.focused
                    && changed
                    && let Some(index) = hit
                    && index > 0
                {
                    self.session_sidebar.set_cursor_index(index);
                    if self.session_sidebar.selected().is_some() {
                        return SidebarInput::Done(InputOutcome::Action(Action::SessionSidebar(
                            SidebarAction::Preview,
                        )));
                    }
                }
                SidebarInput::Done(if changed {
                    InputOutcome::Changed
                } else {
                    InputOutcome::Unchanged
                })
            }
            MouseEventKind::Moved => {
                self.session_sidebar.set_hovered(None);
                SidebarInput::Pass
            }
            MouseEventKind::ScrollUp if on_list => {
                self.session_sidebar.scroll_by(-WHEEL_ROWS);
                SidebarInput::Done(InputOutcome::Changed)
            }
            MouseEventKind::ScrollDown if on_list => {
                self.session_sidebar.scroll_by(WHEEL_ROWS);
                SidebarInput::Done(InputOutcome::Changed)
            }
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight if on_list => {
                SidebarInput::Done(InputOutcome::Unchanged)
            }
            MouseEventKind::Down(MouseButton::Left) if on_list => {
                self.pending_action = None;
                self.session_sidebar.pressed = true;
                if self.session_sidebar.hits_mode_toggle(mouse.column, mouse.row) {
                    self.session_sidebar.cycle_mode();
                    return SidebarInput::Done(InputOutcome::Changed);
                }
                let Some(index) = self.session_sidebar.hit(mouse.row) else {
                    return SidebarInput::Done(InputOutcome::Unchanged);
                };
                self.session_sidebar.set_cursor_index(index);
                SidebarInput::Done(InputOutcome::Action(Action::SessionSidebar(
                    SidebarAction::Open,
                )))
            }
            MouseEventKind::Drag(MouseButton::Left) if self.session_sidebar.pressed => {
                SidebarInput::Done(InputOutcome::Unchanged)
            }
            MouseEventKind::Up(MouseButton::Left) if self.session_sidebar.pressed => {
                self.session_sidebar.pressed = false;
                SidebarInput::Done(InputOutcome::Unchanged)
            }
            MouseEventKind::Down(_) if on_list => SidebarInput::Done(InputOutcome::Unchanged),
            MouseEventKind::Down(_) if self.session_sidebar.focused => {
                // A click in the chat gives it the keyboard, and still does what it does there.
                let effects = super::dispatch::session_sidebar::release(self);
                self.pending_effects.extend(effects);
                SidebarInput::Pass
            }
            _ => SidebarInput::Pass,
        }
    }

    /// An app-wide action started from the list takes the user somewhere else, so the list gives the keyboard up first.
    pub(super) fn leave_session_sidebar_for(&mut self, action: &Action) {
        if self.session_sidebar.focused && !matches!(action, Action::Quit | Action::VoiceToggle) {
            let effects = super::dispatch::session_sidebar::release(self);
            self.pending_effects.extend(effects);
        }
    }
}

fn infer_agent_kind(model_id: Option<&str>, fallback_label: Option<&str>) -> String {
    if let Some(model) = model_id {
        let lower = model.to_ascii_lowercase();
        if lower.contains("claude")
            || lower.contains("opus")
            || lower.contains("sonnet")
            || lower.contains("haiku")
        {
            return "Claude".to_owned();
        }
        if lower == "pi" || lower.starts_with("pi-") || lower.starts_with("pi ") {
            return "Pi".to_owned();
        }
        if lower.contains("codex") || lower.contains("gpt") {
            return "Codex".to_owned();
        }
    }
    if let Some(label) = fallback_label {
        if crate::slash::external_common::is_claude_label(Some(label)) {
            return "Claude".to_owned();
        }
        if crate::slash::external_common::is_pi_label(Some(label)) {
            return "Pi".to_owned();
        }
    }
    "Grok".to_owned()
}
