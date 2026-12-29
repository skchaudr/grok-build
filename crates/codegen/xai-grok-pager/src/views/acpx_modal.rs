pub(crate) mod decision;
pub(crate) mod detail;
pub(crate) mod inspector;
pub(crate) mod ledger;
pub(crate) mod modal_view;
pub(crate) mod run;
pub(crate) mod run_panels;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::acpx::bundle::{self, Run, RunSummary};
use crate::acpx::sessions::{self, SessionSummary};
use crate::acpx::step_agents::{AgentStatus, StepAgent};
use crate::piw::gate::{self as piw_gate, GateAnswer as PiwGateAnswer, GateAnswerer};
use crate::piw::mirror;
use crate::piw::runtime;
use crate::render::line_utils::truncate_str;
use crate::theme::Theme;
use crate::views::action_menu::{ActionMenu, MenuItem, MenuOutcome};
use crate::views::modal_window::{
    self, ModalContentArea, ModalSizing, ModalWindowConfig, ModalWindowOutcome, ModalWindowState,
    Shortcut,
};

use self::decision::{DecisionFlow, FlowOutcome, SendRequest, Update};
use self::detail::{DetailPanel, DetailTarget};
use self::inspector::{InspectorOutcome, InspectorState};
use self::ledger::{GateAnswer, LedgerOutcome, LedgerState, LedgerTab, RowExtra};
use self::run::{RunOutcome, RunViewState};
use self::run_panels::{RUN_PANEL_DETAILS, RUN_PANEL_GRAPH, RUN_PANEL_TEXT, RUN_PANELS, TwoG};
use crate::views::panels::{self, Panels, PanelsKey};

const MAX_TITLE_WIDTH: usize = 72;
/// Below this content width the runs list has no room for a preview beside it.
const PREVIEW_MIN_WIDTH: u16 = 120;
/// Rails and agents are loaded for this many of the newest runs.
const EXTRAS_LIMIT: usize = 80;
/// A session with no live run counts as alive for this long after it was last used.
const SESSION_LIVE_MS: i64 = 5 * 60 * 1000;

mod step_sessions;
use self::step_sessions::RunSessions;

/// The sessions a workflow server run folder holds, by id: `sessions/<id>/events.ndjson`.
fn run_session_logs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir.join("sessions")) else {
        return Vec::new();
    };
    let mut logs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let events = entry.path().join("events.ndjson");
            let id = entry.file_name().to_str()?.to_string();
            events.is_file().then_some((id, events))
        })
        .collect();
    logs.sort();
    logs
}

fn hidden_run_key(id: &str) -> String {
    blake3::hash(id.as_bytes()).to_hex().to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Ledger,
    Run,
    Step,
}

/// A conversation to replay as a transcript; the wiring feeds it to `crate::acp::acpx_feed::convert`.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplayRequest {
    pub events_path: PathBuf,
    pub range: Option<(u64, u64)>,
    pub session_id: String,
    pub title: String,
}

/// A conversation to open in the trace view, following it while it runs.
#[derive(Debug, Clone, PartialEq)]
pub enum LiveOpen {
    /// An agent a step started for itself.
    Agent(StepAgent),
    /// The conversation of an agent step running now; its range has no end yet.
    Step(ReplayRequest),
}

#[derive(Debug, Clone, PartialEq)]
pub enum AcpxOutcome {
    Unchanged,
    Changed,
    Close,
    Copy(String),
    Replay(ReplayRequest),
    OpenLive(LiveOpen),
    /// A gate was answered: start this flow with this input.
    RunFlow { flow_file: PathBuf, input_json: String },
}

struct ModalNotice {
    text: String,
    warning: bool,
}

impl ModalNotice {
    fn warning(text: String) -> Self {
        Self { text, warning: true }
    }
}

pub struct AcpxModalState {
    pub window: ModalWindowState,
    runs_base: Option<PathBuf>,
    sessions_base: Option<PathBuf>,
    hidden_runs_dir: Option<PathBuf>,
    runs_snapshot: Vec<RunSummary>,
    ledger: LedgerState,
    run_view: Option<RunViewState>,
    inspector: Option<(usize, InspectorState)>,
    mode: Mode,
    help_open: bool,
    notice: Option<ModalNotice>,
    /// The right-hand panel for the open run view (selected stage beside a run).
    detail: DetailPanel,
    /// Compact read-only preview for the opening ledger screen (kept separate from `detail`).
    ledger_preview: LedgerPreviewState,
    /// The run selected in the list, loaded for the preview.
    preview: Option<Run>,
    /// Rail and agents per run id, with the `updated_ms` they were read at.
    extras: HashMap<String, (i64, RowExtra)>,
    /// Gate answers per run id for runs beyond `EXTRAS_LIMIT`.
    answers: HashMap<String, Option<GateAnswer>>,
    /// Answers being sent to pi-workflows gates, polled on the one-second tick.
    answerers: Vec<GateAnswerer>,
    /// The open question view of a pi-workflows decision gate. While it is open it owns every key and paste.
    decision: Option<DecisionFlow>,
    /// The one reply being sent from `decision`; it outlives the view so its result is still reported.
    decision_answer: Option<GateAnswerer>,
    /// The mirrored run whose folder the run view is open on, so closing the
    /// view can release it.
    open_mirror_run: Option<String>,
    /// Where the right-hand preview or run-detail panel was last drawn, for the mouse wheel.
    detail_rect: Option<Rect>,
    /// The `g` menu over the current screen.
    menu: Option<ActionMenu>,
    /// Which of the run screen's panels are on, and the `c` popup.
    panels: Panels,
    /// A theme picked in the popup, until the owner of this screen takes it.
    theme_choice: Option<String>,
    /// Opened on one run with no list behind it: Esc closes instead of showing the list.
    run_only: bool,
    /// Shown inside the workflows hub, which drafts the request of `a`.
    in_hub: bool,
    ask_agent: bool,
    /// The first `g` of `gg` in the text view.
    two_g: TwoG,
    /// The folder Home reads the workflow server's runs from, so both list the same runs.
    runs_mirror: Option<PathBuf>,
    /// The first row of the key list while `?` shows it.
    help_scroll: usize,
    /// acpx's own session records, as last read from disk.
    acpx_sessions: Vec<SessionSummary>,
    /// The agent sessions of each run, by run id, with the `updated_ms` they were read at.
    run_sessions: HashMap<String, (i64, RunSessions)>,
    /// `m` on the Run screen: the prompt bar for a message to the running agent step. It owns every key.
    step_message: Option<StepMessageBar>,
    /// The `step.message` request on the wire: (requestId, step), polled for the server's answer.
    step_message_sent: Option<(String, String)>,
    /// The last send/delivery result for the transcript status line, shown for 8 seconds.
    step_message_note: Option<(String, std::time::Instant)>,
}

/// The one-row prompt bar of `m`: the run and step it talks to, and the text typed so far.
struct StepMessageBar {
    run_id: String,
    node_id: String,
    text: String,
}

impl AcpxModalState {
    pub fn open() -> Self {
        let home = xai_grok_shell::util::grok_home::grok_home();
        let hidden_runs_dir = (home.as_os_str() != ".").then(|| home.join("acpx-hidden-runs"));
        let mut state = Self::open_with_hidden_runs(
            bundle::runs_base(),
            sessions::sessions_base(),
            hidden_runs_dir,
        );
        state.panels.remember_in(crate::views::panels::store_path());
        state
    }

    /// The screens as the workflows hub opens them: its run folder and its panel choices.
    pub fn open_for(runs_base: Option<PathBuf>, panel_store: Option<PathBuf>) -> Self {
        let mut state = if cfg!(test) {
            Self::open_with_hidden_runs(runs_base, None, None)
        } else {
            let home = xai_grok_shell::util::grok_home::grok_home();
            let hidden_runs_dir = (home.as_os_str() != ".").then(|| home.join("acpx-hidden-runs"));
            Self::open_with_hidden_runs(runs_base, sessions::sessions_base(), hidden_runs_dir)
        };
        state.panels.remember_in(panel_store);
        state.in_hub = true;
        state
    }

    #[cfg(test)]
    pub fn open_at(runs_base: Option<PathBuf>, sessions_base: Option<PathBuf>) -> Self {
        Self::open_with_hidden_runs(runs_base, sessions_base, None)
    }

    fn open_with_hidden_runs(
        runs_base: Option<PathBuf>,
        sessions_base: Option<PathBuf>,
        hidden_runs_dir: Option<PathBuf>,
    ) -> Self {
        let mut state = Self {
            window: ModalWindowState::new(),
            runs_base,
            sessions_base,
            hidden_runs_dir,
            runs_snapshot: Vec::new(),
            ledger: LedgerState::new(),
            run_view: None,
            inspector: None,
            mode: Mode::Ledger,
            help_open: false,
            notice: None,
            detail: DetailPanel::new(),
            ledger_preview: LedgerPreviewState::new(),
            preview: None,
            extras: HashMap::new(),
            answers: HashMap::new(),
            answerers: Vec::new(),
            decision: None,
            decision_answer: None,
            open_mirror_run: None,
            detail_rect: None,
            menu: None,
            panels: Panels::new("run", &RUN_PANELS),
            theme_choice: None,
            run_only: false,
            in_hub: false,
            ask_agent: false,
            two_g: TwoG::default(),
            runs_mirror: None,
            help_scroll: 0,
            acpx_sessions: Vec::new(),
            run_sessions: HashMap::new(),
            step_message: None,
            step_message_sent: None,
            step_message_note: None,
        };
        state.rescan_runs();
        state.rescan_sessions();
        state
    }

    pub fn open_run(&mut self, dir: &Path) -> bool {
        self.release_open_mirror_run();
        match bundle::load_run(dir) {
            Ok(run) => {
                let run_id = run.summary.run_id.clone();
                self.watch_open_mirror_run(dir, &run_id);
                let mut view = RunViewState::new(run);
                view.set_answered(self.ledger.answered_choice(&run_id).map(str::to_string));
                view.set_settings(bundle::node_settings(dir), bundle::step_settings(dir));
                view.set_panels(self.run_panels_on());
                self.run_only = false;
                self.panels.close_popup();
                self.run_view = Some(view);
                self.inspector = None;
                self.detail.set_focused(false);
                self.ledger_preview.clear_focus();
                self.mode = Mode::Run;
                self.help_open = false;
                self.notice = None;
                true
            }
            Err(err) => {
                self.set_notice(format!("cannot open run: {err}"));
                false
            }
        }
    }

    /// Open the run screen with no list behind it: Esc on it closes this screen.
    pub fn open_run_only(&mut self, dir: &Path) -> bool {
        let opened = self.open_run(dir);
        self.run_only = opened;
        opened
    }

    /// The run on the run screen and its selected finished step.
    pub fn run_on_screen(&self) -> Option<(&Run, Option<usize>)> {
        let rv = self.run_view.as_ref()?;
        Some((rv.run(), rv.selected_step()))
    }

    /// A theme picked in the panels popup, once.
    pub fn take_theme(&mut self) -> Option<String> {
        self.theme_choice.take()
    }

    /// Whether `a` asked for a request to an agent about this run, once.
    pub fn take_ask_agent(&mut self) -> bool {
        std::mem::take(&mut self.ask_agent)
    }

    /// Show the sessions in the list, as `s` does.
    pub fn show_sessions(&mut self) {
        self.ledger.lines_show(LedgerTab::Sessions);
    }

    pub fn showing_sessions(&self) -> bool {
        self.mode == Mode::Ledger && self.ledger.tab() == LedgerTab::Sessions
    }

    /// Read the workflow server's runs from this folder, as Home does, whether or not the
    /// server is up.
    pub fn set_runs_mirror(&mut self, root: Option<PathBuf>) {
        if root.is_some() && root != self.runs_mirror {
            self.runs_mirror = root;
            self.rescan_runs();
        }
    }

    fn run_panels_on(&self) -> [bool; 4] {
        [0, 1, 2, 3].map(|index| self.panels.is_on(index))
    }

    /// A number key or `c` on the run screen, as on Home; None for any other key. While the run
    /// waits on a question with numbered choices the digits answer it, and the popup switches.
    fn run_panel_key(&mut self, key: &KeyEvent) -> Option<AcpxOutcome> {
        if key.kind == KeyEventKind::Release {
            return None;
        }
        let rv = self.run_view.as_ref()?;
        if rv.captures_keys() || rv.graph_zoomed() || rv.detail_zoomed() {
            return None;
        }
        if matches!(key.code, KeyCode::Char('1'..='9')) && rv.gate_takes_digits() {
            return None;
        }
        // `v` was the graph's key before the panels; it stays as another key for 1.
        let outcome = if key.code == KeyCode::Char('v')
            && key.modifiers.is_empty()
            && !self.detail.is_focused()
        {
            self.panels.handle_key(&KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE))
        } else {
            self.panels.handle_key(key)
        };
        self.after_run_panels(outcome)
    }

    /// The panels are the only record of what is on: the run view draws from them.
    fn after_run_panels(&mut self, outcome: PanelsKey) -> Option<AcpxOutcome> {
        match outcome {
            PanelsKey::Unhandled => None,
            PanelsKey::Changed => Some(AcpxOutcome::Changed),
            PanelsKey::Toggled(index) => {
                if index == RUN_PANEL_TEXT && !self.panels.is_on(RUN_PANEL_TEXT) {
                    self.detail.set_focused(false);
                }
                let on = self.run_panels_on();
                if let Some(rv) = self.run_view.as_mut() {
                    rv.set_panels(on);
                }
                if let Some(error) = self.panels.take_error() {
                    self.set_notice(error);
                }
                Some(AcpxOutcome::Changed)
            }
            PanelsKey::Theme(name) => {
                self.theme_choice = Some(name);
                Some(AcpxOutcome::Changed)
            }
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn wants_poll(&self) -> bool {
        match self.mode {
            // Runs are started outside the pager, so the list is always re-read.
            Mode::Ledger => true,
            // A gate answer in flight must keep ticking even when the parked
            // run itself shows nothing new.
            Mode::Run | Mode::Step => {
                !self.answerers.is_empty()
                    || self.step_message_sent.is_some()
                    || self.decision.is_some()
                    || self.decision_answer.is_some()
                    || self
                        .run_view
                        .as_ref()
                        .is_some_and(|rv| rv.run().summary.status.is_live())
            }
        }
    }

    pub fn poll(&mut self) -> bool {
        let answerers_changed = self.poll_answerers() | self.poll_decision() | self.poll_step_message();
        match self.mode {
            Mode::Ledger => {
                let runs_changed = self.rescan_runs();
                runs_changed | answerers_changed
            }
            Mode::Run | Mode::Step => {
                let Some(rv) = self.run_view.as_mut() else {
                    return answerers_changed;
                };
                if bundle::refresh(rv.run_mut()) {
                    let dir = rv.run().summary.dir.clone();
                    rv.set_settings(bundle::node_settings(&dir), bundle::step_settings(&dir));
                    rv.sync();
                    true
                } else {
                    // The run's own files only change between steps; its live text grows meanwhile.
                    rv.refresh_live_calls() | answerers_changed
                }
            }
        }
    }

    pub fn wants_esc(&self) -> bool {
        self.help_open
            || self.menu.is_some()
            || self.step_message.is_some()
            || self.decision.is_some()
            || self.mode != Mode::Ledger
            || !self.ledger.lines_esc_closes()
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().map(|notice| notice.text.as_str())
    }

    /// One line shown at the bottom until the next key.
    pub fn set_notice(&mut self, text: String) {
        self.notice = Some(ModalNotice::warning(text));
    }

    pub fn report_copy(&mut self, delivery: &crate::clipboard::CopyDelivery) {
        let confirmed = matches!(delivery, crate::clipboard::CopyDelivery::Clipboard { result, .. }
            if result.delivery.is_confirmed());
        self.notice = Some(ModalNotice {
            text: delivery.toast_message().into_owned(),
            warning: !confirmed,
        });
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> AcpxOutcome {
        let had_notice = self.notice.take().is_some();
        if key.kind != KeyEventKind::Release && key.code != KeyCode::Char('g') {
            self.two_g = TwoG::default();
        }
        // The `m` prompt bar is open and takes every key.
        if self.step_message.is_some() {
            return self.step_message_key(key);
        }
        // The panels popup is open and takes every key.
        if self.mode == Mode::Run && self.panels.popup_open() {
            let outcome = self.panels.handle_key(key);
            return self.after_run_panels(outcome).unwrap_or(if had_notice {
                AcpxOutcome::Changed
            } else {
                AcpxOutcome::Unchanged
            });
        }

        // An open question view owns the keyboard: no help, scroll or run shortcut may see these keys.
        if let Some(flow) = self.decision.as_mut() {
            let outcome = flow.handle_key(key);
            return self.apply_flow_outcome(outcome, had_notice);
        }

        if self.help_open {
            if key.kind == KeyEventKind::Release {
                return AcpxOutcome::Unchanged;
            }
            // The arrows scroll the keys; any other key closes them.
            match panels::help_scroll(key) {
                Some(delta) => self.help_scroll = self.help_scroll.saturating_add_signed(delta),
                None => self.help_open = false,
            }
            return AcpxOutcome::Changed;
        }

        let captures = match self.mode {
            Mode::Ledger => self.ledger.captures_text() || self.ledger.lines_popup_open(),
            Mode::Run => self.run_view.as_ref().is_some_and(|rv| rv.captures_keys()),
            Mode::Step => false,
        };
        if let Some(menu) = self.menu.as_mut() {
            return match menu.handle_key(key) {
                MenuOutcome::Unchanged if had_notice => AcpxOutcome::Changed,
                MenuOutcome::Unchanged => AcpxOutcome::Unchanged,
                MenuOutcome::Changed => AcpxOutcome::Changed,
                MenuOutcome::Close => {
                    self.menu = None;
                    AcpxOutcome::Changed
                }
                MenuOutcome::Choose { keys, stay } => self.run_menu_choice(&keys, stay),
            };
        }
        if !captures && matches!(key.code, KeyCode::Char('?')) {
            self.help_open = true;
            self.help_scroll = 0;
            return AcpxOutcome::Changed;
        }
        if key.code == KeyCode::Char('g')
            && key.kind != KeyEventKind::Release
            && !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            && let Some(items) = self.menu_items()
        {
            self.menu = Some(ActionMenu::new("Menu", items));
            return AcpxOutcome::Changed;
        }
        let outcome = match self.mode {
            Mode::Ledger => self.handle_ledger_key(key),
            Mode::Run => self.handle_run_key(key),
            Mode::Step => self.handle_step_key(key),
        };

        if outcome == AcpxOutcome::Unchanged && had_notice {
            AcpxOutcome::Changed
        } else {
            outcome
        }
    }

    /// Hand the screen the keys of the chosen menu row; a setting leaves the menu open.
    fn run_menu_choice(&mut self, keys: &[KeyEvent], stay: bool) -> AcpxOutcome {
        let menu = self.menu.take();
        let mut outcome = AcpxOutcome::Changed;
        for key in keys {
            outcome = self.handle_key(key);
        }
        if stay && let (Some(mut menu), Some(items)) = (menu, self.menu_items()) {
            menu.set_items(items);
            self.menu = Some(menu);
        }
        match outcome {
            AcpxOutcome::Unchanged => AcpxOutcome::Changed,
            other => other,
        }
    }

    /// Every action of the current screen; None where typed letters are text.
    fn menu_items(&self) -> Option<Vec<MenuItem>> {
        let ch = KeyCode::Char;
        let mut items = match self.mode {
            Mode::Ledger if self.ledger.captures_text() || self.ledger.lines_popup_open() => {
                return None;
            }
            Mode::Ledger => self.ledger.lines_menu(),
            Mode::Run => {
                let rv = self.run_view.as_ref()?;
                if rv.captures_keys() {
                    return None;
                }
                if self.detail.is_focused() {
                    // The text view has gg for its top, so `g` is not a menu there.
                    return None;
                }
                let mut items = Vec::new();
                let has_gate = self.open_run_decision_gate().is_some();
                let can_msg = self.step_message_target().is_ok();
                if has_gate || can_msg {
                    items.push(MenuItem::section("Action needed"));
                    if has_gate {
                        items.push(MenuItem::action("Decide gate", ch('d')));
                    }
                    if can_msg {
                        items.push(MenuItem::action("Message the running agent", ch('m')));
                    }
                }
                items.extend(rv.menu_items());
                if !rv.graph_zoomed() {
                    items.push(MenuItem::action("Panels and theme", ch('c')));
                    if self.in_hub {
                        items.push(MenuItem::action("Ask an agent about it", ch('a')));
                    }
                }
                items
            }
            Mode::Step => self.inspector.as_ref()?.1.menu_items(),
        };
        items.push(MenuItem::action("Every key", ch('?')));
        Some(items)
    }

    /// Pasted text. Only an open reply editor takes it; nothing else in the modal reads paste.
    pub fn handle_paste(&mut self, text: &str) -> AcpxOutcome {
        // The `m` prompt bar is one row: pasted lines join with spaces.
        if let Some(bar) = self.step_message.as_mut() {
            bar.text.push_str(&text.split(['\r', '\n']).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "));
            return AcpxOutcome::Changed;
        }
        let Some(flow) = self.decision.as_mut() else {
            return AcpxOutcome::Unchanged;
        };
        let outcome = flow.handle_paste(text);
        self.apply_flow_outcome(outcome, false)
    }

    pub fn handle_mouse(&mut self, mouse: &MouseEvent) -> AcpxOutcome {
        match modal_window::handle_modal_mouse(
            &mut self.window,
            mouse.kind,
            mouse.column,
            mouse.row,
        ) {
            ModalWindowOutcome::CloseRequested => AcpxOutcome::Close,
            ModalWindowOutcome::Handled
            | ModalWindowOutcome::TabChanged(_)
            | ModalWindowOutcome::ShortcutActivated(_)
            | ModalWindowOutcome::CollapseGroup
            | ModalWindowOutcome::ExpandGroup
            | ModalWindowOutcome::CollapseDetails
            | ModalWindowOutcome::ExpandDetails
            | ModalWindowOutcome::JumpToParent(_) => AcpxOutcome::Changed,
            ModalWindowOutcome::Unhandled => {
                if self.help_open {
                    return AcpxOutcome::Unchanged;
                }
                if let Some(flow) = self.decision.as_mut() {
                    let outcome = match mouse.kind {
                        MouseEventKind::ScrollUp => flow.scroll_by(-3),
                        MouseEventKind::ScrollDown => flow.scroll_by(3),
                        _ => FlowOutcome::Unchanged,
                    };
                    return self.apply_flow_outcome(outcome, false);
                }
                let delta = match mouse.kind {
                    MouseEventKind::ScrollUp => -3,
                    MouseEventKind::ScrollDown => 3,
                    MouseEventKind::Down(MouseButton::Left) => return self.click_agent(mouse),
                    _ => return AcpxOutcome::Unchanged,
                };
                let over_detail = self.detail_rect.is_some_and(|r| {
                    mouse.column >= r.x
                        && mouse.column < r.x + r.width
                        && mouse.row >= r.y
                        && mouse.row < r.y + r.height
                });
                if over_detail {
                    match self.mode {
                        Mode::Ledger => {
                            return if self.ledger_preview.scroll(delta) {
                                AcpxOutcome::Changed
                            } else {
                                AcpxOutcome::Unchanged
                            };
                        }
                        Mode::Run => {
                            return if self.detail.scroll(delta) {
                                AcpxOutcome::Changed
                            } else {
                                AcpxOutcome::Unchanged
                            };
                        }
                        Mode::Step => {}
                    }
                }
                let moved = match self.mode {
                    Mode::Ledger => self.ledger.scroll(delta),
                    Mode::Run => self.run_view.as_mut().is_some_and(|rv| {
                        rv.graph_wheel(mouse.column, mouse.row, delta)
                            .unwrap_or_else(|| rv.scroll(delta))
                    }),
                    Mode::Step => self
                        .inspector
                        .as_mut()
                        .is_some_and(|(_, ins)| ins.scroll(delta)),
                };
                if moved {
                    AcpxOutcome::Changed
                } else {
                    AcpxOutcome::Unchanged
                }
            }
        }
    }

    /// A click on an agent of the step picks it; a click on the picked one opens it.
    fn click_agent(&mut self, mouse: &MouseEvent) -> AcpxOutcome {
        let covered = self.menu.is_some()
            || self.step_message.is_some()
            || self.panels.popup_open()
            || self.run_view.as_ref().is_none_or(|rv| rv.captures_keys());
        let Some(pane) = self.detail_rect.filter(|_| self.mode == Mode::Run && !covered) else {
            return AcpxOutcome::Unchanged;
        };
        if !pane.contains(ratatui::layout::Position::new(mouse.column, mouse.row)) {
            return AcpxOutcome::Unchanged;
        }
        match self.detail.click_agent(usize::from(mouse.row - pane.y)) {
            None => AcpxOutcome::Unchanged,
            Some(false) => AcpxOutcome::Changed,
            Some(true) => self.open_agent(),
        }
    }

    /// The selected step's agent that was picked last.
    pub(crate) fn picked_agent(&self) -> Option<&StepAgent> {
        let key = self.detail.picked_key()?;
        self.run_view.as_ref()?.selected_agents().into_iter().find(|agent| agent.key == key)
    }

    pub(crate) fn pick_agent(&mut self, key: &str) {
        self.detail.pick(key);
    }

    /// The selected step's agents that are running.
    pub(crate) fn running_agents(&self) -> Vec<&StepAgent> {
        let agents = self.run_view.as_ref().map(RunViewState::selected_agents).unwrap_or_default();
        agents.into_iter().filter(|agent| agent.status == AgentStatus::Running).collect()
    }

    /// The running agent after the picked one, around the end of the list; before it with `back`.
    pub(crate) fn next_running_agent(&self, back: bool) -> Option<StepAgent> {
        let agents = self.run_view.as_ref()?.selected_agents();
        let at = agents.iter().position(|agent| Some(agent.key.as_str()) == self.detail.picked_key())?;
        let len = agents.len();
        (1..len)
            .map(|step| if back { at + len - step } else { at + step })
            .map(|index| agents[index % len])
            .find(|agent| agent.status == AgentStatus::Running)
            .cloned()
    }

    fn open_agent(&self) -> AcpxOutcome {
        match self.detail.cursor_agent() {
            Some(agent) => AcpxOutcome::OpenLive(LiveOpen::Agent(agent.clone())),
            None => AcpxOutcome::Unchanged,
        }
    }

    fn rescan_runs(&mut self) -> bool {
        let runs = match self.runs_mirror.as_deref() {
            Some(root) => runtime::list_runs_merged(self.runs_base.as_deref(), Some(root)),
            None => runtime::list_runs_with_mirror(self.runs_base.as_deref()),
        };
        let changed = runs != self.runs_snapshot;
        self.runs_snapshot = runs.clone();
        self.load_extras(&runs);
        self.ledger.set_runs(runs);
        if let Some(rv) = self.run_view.as_mut() {
            let run_id = rv.run().summary.run_id.clone();
            rv.set_answered(self.ledger.answered_choice(&run_id).map(str::to_string));
        }
        // What is alive follows the runs, so the sessions are put together again.
        self.merge_sessions();
        let hidden_changed = self.refresh_hidden_runs();
        changed || hidden_changed
    }

    fn hidden_run_marker(&self, id: &str) -> Option<PathBuf> {
        // Run IDs are external data. Use an opaque filename even for malformed IDs.
        Some(self.hidden_runs_dir.as_ref()?.join(hidden_run_key(id)))
    }

    fn refresh_hidden_runs(&mut self) -> bool {
        let markers: std::collections::HashSet<_> = self
            .hidden_runs_dir
            .as_ref()
            .and_then(|dir| std::fs::read_dir(dir).ok())
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|entry| entry.file_name())
            .collect();
        let hidden = self
            .runs_snapshot
            .iter()
            .filter(|run| markers.contains(std::ffi::OsStr::new(&hidden_run_key(&run.run_id))))
            .map(|run| run.run_id.clone())
            .collect();
        self.ledger.set_hidden_runs(hidden)
    }

    fn set_run_hidden(&mut self, id: &str, hidden: bool) -> std::io::Result<()> {
        let marker = self
            .hidden_run_marker(id)
            .ok_or_else(|| std::io::Error::other("Grok home is unavailable"))?;
        if hidden {
            if let Some(dir) = marker.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // An empty marker is the whole preference. Independent runs never overwrite one another.
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(marker)?;
        } else if let Err(err) = std::fs::remove_file(marker)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            return Err(err);
        }
        Ok(())
    }

    /// Rail, agents and question for the newest runs. A run is re-read only when acpx has written it since.
    fn load_extras(&mut self, runs: &[RunSummary]) {
        let now = now_ms();
        let mut kept = HashMap::new();
        for summary in runs.iter().take(EXTRAS_LIMIT) {
            let cached = self.extras.remove(&summary.run_id).filter(|(at, _)| *at == summary.updated_ms);
            let (at, mut extra) = cached.unwrap_or_else(|| (summary.updated_ms, row_extra(summary)));
            extra.stalled = bundle::is_stalled(summary, now);
            kept.insert(summary.run_id.clone(), (at, extra));
        }
        let mut all_extras: HashMap<String, RowExtra> = kept
            .iter()
            .map(|(id, (_, extra))| (id.clone(), extra.clone()))
            .collect();
        for summary in runs.iter().skip(EXTRAS_LIMIT) {
            let answers = self
                .answers
                .entry(summary.run_id.clone())
                .or_insert_with(|| read_run_answers(&summary.dir))
                .clone();
            all_extras.insert(
                summary.run_id.clone(),
                RowExtra { answers, ..RowExtra::default() },
            );
        }
        self.ledger.set_extras(all_extras);
        self.extras = kept;
    }

    /// Keep `preview` on the run selected in the list.
    fn sync_preview(&mut self) {
        let Some(selected) = self.ledger.selected_run() else {
            self.preview = None;
            return;
        };
        let fresh = self
            .preview
            .as_ref()
            .is_some_and(|p| p.summary.dir == selected.dir && p.summary.updated_ms == selected.updated_ms);
        if !fresh {
            self.preview = bundle::load_run(&selected.dir).ok();
        }
    }

    /// Synchronize the compact opening-screen preview with the current ledger selection.
    fn sync_ledger_preview(&mut self) {
        if self.ledger.tab() != self::ledger::LedgerTab::Flows {
            self.preview = None;
            self.ledger_preview.sync(PreviewIdentity::None, Vec::new());
            return;
        }

        if let Some((label, count)) = self.ledger.selected_waiting_group() {
            self.preview = None;
            let identity = PreviewIdentity::WaitingGroup {
                label: label.to_string(),
                count,
            };
            let lines = build_waiting_group_preview_lines(label, count);
            self.ledger_preview.sync(identity, lines);
            return;
        }

        self.sync_preview();
        let Some(selected) = self.ledger.selected_run() else {
            self.ledger_preview.sync(PreviewIdentity::None, Vec::new());
            return;
        };

        let run_id = selected.run_id.clone();
        let finished_group = self.ledger.selected_run_is_finished_group();
        let answered = self.ledger.answered_choice(&run_id).map(str::to_string);
        let stalled = self
            .extras
            .get(&run_id)
            .is_some_and(|(_, extra)| extra.stalled);
        let extra_question = self
            .extras
            .get(&run_id)
            .and_then(|(_, extra)| extra.question.as_deref());
        let identity = PreviewIdentity::Run {
            run_id: run_id.clone(),
            updated_ms: selected.updated_ms,
            finished_group,
            answered: answered.clone(),
            stalled,
        };
        let loaded = self
            .preview
            .as_ref()
            .filter(|run| run.summary.run_id == run_id);
        let lines = build_run_preview_lines(
            selected,
            loaded,
            finished_group,
            answered.as_deref(),
            stalled,
            extra_question,
        );
        self.ledger_preview.sync(identity, lines);
    }

    fn rescan_sessions(&mut self) {
        self.acpx_sessions = self
            .sessions_base
            .as_deref()
            .map(sessions::list_sessions)
            .unwrap_or_default();
        self.merge_sessions();
    }

    /// The sessions list: one row for each agent session of every run, acpx's and the workflow
    /// server's alike, and acpx's own records that no run's row covers already.
    /// In this list `closed` says the session is not alive now: it is not the session of the
    /// running step of a live run, and it was not used in the last few minutes. A record's own
    /// `closed` is false for every old session, so it cannot say that alone.
    fn merge_sessions(&mut self) {
        let now = now_ms();
        let mut live_records = std::collections::HashSet::new();
        let mut covered_records = std::collections::HashSet::new();
        let mut covered_sessions = std::collections::HashSet::new();
        let mut list = Vec::new();
        let mut kept = HashMap::new();
        for run in &self.runs_snapshot {
            let live = run.status.is_live() && !bundle::is_stalled(run, now);
            // A run folder is read again only when the run has changed since.
            let (at, found) = match self.run_sessions.remove(&run.run_id) {
                Some(cached) if cached.0 == run.updated_ms => cached,
                _ => (run.updated_ms, step_sessions::load(&run.dir)),
            };
            if live {
                live_records.extend(found.records.iter().cloned());
            }
            // The run's rows stand for its acpx records when each of them can be replayed.
            if !found.rows.is_empty() && found.rows.iter().all(|row| row.has_events) {
                covered_records.extend(found.records.iter().cloned());
            }
            let run_title = if run.title.is_empty() { &run.flow_name } else { &run.title };
            for row in &found.rows {
                if row.has_events && !row.acp_session_id.is_empty() {
                    covered_sessions.insert(row.acp_session_id.clone());
                }
                let alive = live && row.running;
                list.push(SessionSummary {
                    record_id: format!("{}:{}", run.run_id, row.key),
                    acp_session_id: row.session_id.clone(),
                    name: run.flow_name.clone(),
                    title: row.title(run_title, found.rows.len()),
                    agent: if row.agent.is_empty() {
                        "workflow".to_string()
                    } else {
                        row.agent.clone()
                    },
                    model: row.model.clone(),
                    cwd: String::new(),
                    created_ms: if row.started_ms > 0 { row.started_ms } else { run.started_ms },
                    last_used_ms: if alive || row.last_used_ms == 0 {
                        run.updated_ms
                    } else {
                        row.last_used_ms
                    },
                    closed: !alive,
                    messages: 0,
                    tokens: 0,
                    cost_usd: None,
                    stream_path: row.events.clone(),
                });
            }
            kept.insert(run.run_id.clone(), (at, found));
        }
        self.run_sessions = kept;
        for sess in &self.acpx_sessions {
            // A run's row shows this session already, with its step and its model.
            if covered_records.contains(&sess.record_id)
                || (!sess.acp_session_id.is_empty()
                    && covered_sessions.contains(&sess.acp_session_id))
            {
                continue;
            }
            let alive = live_records.contains(&sess.record_id)
                || now.saturating_sub(sess.last_used_ms) <= SESSION_LIVE_MS;
            let mut sess = sess.clone();
            sess.closed = sess.closed || !alive;
            list.push(sess);
        }
        self.ledger.set_sessions(list);
    }

    /// All runs and sessions: one list screen, the same keys for both.
    fn handle_ledger_key(&mut self, key: &KeyEvent) -> AcpxOutcome {
        match self.ledger.lines_key(key) {
            LedgerOutcome::Unchanged => AcpxOutcome::Unchanged,
            LedgerOutcome::Changed => AcpxOutcome::Changed,
            LedgerOutcome::OpenRun(dir) => {
                self.open_run(&dir);
                AcpxOutcome::Changed
            }
            LedgerOutcome::OpenSession(s) => {
                // A step that has only just started may have written no log yet.
                if s.stream_path.is_file() {
                    AcpxOutcome::Replay(session_replay(s))
                } else {
                    self.set_notice("This session has no event log to replay yet".to_string());
                    AcpxOutcome::Changed
                }
            }
            LedgerOutcome::Copy(text) => AcpxOutcome::Copy(text),
            LedgerOutcome::SetRunHidden { id, hidden } => {
                match self.set_run_hidden(&id, hidden) {
                    Ok(()) => {
                        self.refresh_hidden_runs();
                        self.notice = Some(ModalNotice {
                            text: if hidden {
                                "Run hidden · c shows hidden runs"
                            } else {
                                "Run restored"
                            }
                            .into(),
                            warning: false,
                        });
                    }
                    Err(err) => self.set_notice(format!(
                        "Could not {} run: {err}",
                        if hidden { "hide" } else { "restore" }
                    )),
                }
                AcpxOutcome::Changed
            }
            LedgerOutcome::Rescan => {
                self.rescan_runs();
                self.rescan_sessions();
                AcpxOutcome::Changed
            }
            LedgerOutcome::Theme(name) => {
                self.theme_choice = Some(name);
                AcpxOutcome::Changed
            }
            LedgerOutcome::Close => AcpxOutcome::Close,
        }
    }

    /// A mirrored run was opened: keep mirroring it in full.
    fn watch_open_mirror_run(&mut self, dir: &Path, bundle_run_id: &str) {
        self.open_mirror_run = None;
        let Some(root) = runtime::mirror().map(|m| m.root().to_path_buf()) else {
            return;
        };
        if !mirror::is_mirror_dir(&root, dir) {
            return;
        }
        let run_id = mirror::run_id_of_folder(dir).unwrap_or_else(|| bundle_run_id.to_string());
        if let Some(m) = runtime::mirror() {
            m.want_run(&run_id);
        }
        self.open_mirror_run = Some(run_id);
    }

    /// The run view left its run (back, another run opened, modal closed): a
    /// finished mirror run stops being watched.
    pub fn release_open_mirror_run(&mut self) {
        if let Some(run_id) = self.open_mirror_run.take() {
            if let Some(m) = runtime::mirror() {
                m.release_run(&run_id);
            }
        }
    }

    /// `/acpx cancel` with no flow of ours running: cancel the mirrored run
    /// the run view is open on, through the server.
    pub fn cancel_open_mirror_run(&mut self) -> bool {
        let Some(rv) = self.run_view.as_ref() else {
            return false;
        };
        let dir = rv.run().summary.dir.clone();
        if !rv.run().summary.status.is_live() {
            return false;
        }
        let Some(m) = runtime::mirror() else {
            return false;
        };
        if !mirror::is_mirror_dir(m.root(), &dir) {
            return false;
        }
        let Some(run_id) = mirror::run_id_of_folder(&dir) else {
            return false;
        };
        let request = m
            .client()
            .send("run.cancel", Some(&run_id), None, serde_json::json!({}));
        let _ = request;
        self.set_notice(format!("{run_id}: cancel sent"));
        true
    }

    /// The run and step `m` would message, or why this step cannot take a message.
    fn step_message_target(&self) -> Result<(String, String), &'static str> {
        let Some(rv) = self.run_view.as_ref() else {
            return Err("the step is not running any more");
        };
        let run = rv.run();
        if !run.summary.status.is_live() {
            return Err("the step is not running any more");
        }
        let node_id = rv.running_agent_node_result()?;
        let Some(m) = runtime::mirror() else {
            return Err("the run was not started through the workflow server");
        };
        if !mirror::is_mirror_dir(m.root(), &run.summary.dir) {
            return Err("the run was not started through the workflow server");
        }
        let Some(run_id) = mirror::run_id_of_folder(&run.summary.dir) else {
            return Err("the run was not started through the workflow server");
        };
        Ok((run_id, node_id))
    }

    /// Open the `m` prompt bar for the selected running agent step, or say why not.
    pub(crate) fn begin_step_message(&mut self) -> Result<(), &'static str> {
        let (run_id, node_id) = self.step_message_target()?;
        self.step_message = Some(StepMessageBar { run_id, node_id, text: String::new() });
        Ok(())
    }

    /// Whether the `m` prompt bar is currently open.
    pub(crate) fn step_message_open(&self) -> bool {
        self.step_message.is_some()
    }

    /// Forward a key to the `m` prompt bar; true when something changed.
    pub(crate) fn step_message_input(&mut self, key: &KeyEvent) -> bool {
        matches!(self.step_message_key(key), AcpxOutcome::Changed)
    }

    /// Status line for a parked transcript: the prompt while typing, else the last result for 8 seconds.
    pub(crate) fn step_message_line(&self) -> Option<String> {
        if let Some(bar) = self.step_message.as_ref() {
            return Some(format!("message {} ❯ {}▏  Enter send · Esc cancel", bar.node_id, bar.text));
        }
        let (text, at) = self.step_message_note.as_ref()?;
        (at.elapsed() < std::time::Duration::from_secs(8)).then(|| text.clone())
    }

    /// Keys while the `m` prompt bar is open: typed text, Backspace, Enter sends, Esc cancels.
    fn step_message_key(&mut self, key: &KeyEvent) -> AcpxOutcome {
        if key.kind == KeyEventKind::Release {
            return AcpxOutcome::Unchanged;
        }
        let Some(bar) = self.step_message.as_mut() else {
            return AcpxOutcome::Unchanged;
        };
        match key.code {
            KeyCode::Esc => {
                self.step_message = None;
            }
            KeyCode::Enter => {
                let text = bar.text.trim().to_string();
                if text.is_empty() {
                    return AcpxOutcome::Unchanged;
                }
                let Some(bar) = self.step_message.take() else {
                    return AcpxOutcome::Unchanged;
                };
                let Some(m) = runtime::mirror() else {
                    let note = "message not sent: the workflow server is not connected".to_string();
                    self.step_message_note = Some((note.clone(), std::time::Instant::now()));
                    self.set_notice(note);
                    return AcpxOutcome::Changed;
                };
                // Sent once: the server keeps no record, so a repeat would deliver it twice.
                let request = m.client().send_step_message(&bar.run_id, &text, false);
                self.step_message_sent = Some((request, bar.node_id.clone()));
                let note = format!("message sent to {}", bar.node_id);
                self.step_message_note = Some((note.clone(), std::time::Instant::now()));
                self.notice = Some(ModalNotice { text: note, warning: false });
            }
            KeyCode::Backspace => {
                bar.text.pop();
            }
            KeyCode::Char(ch) if !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                bar.text.push(ch);
            }
            _ => return AcpxOutcome::Unchanged,
        }
        AcpxOutcome::Changed
    }

    /// The server's answer to the message sent from the bar; true when it arrived.
    fn poll_step_message(&mut self) -> bool {
        let Some((request, node)) = self.step_message_sent.as_ref() else {
            return false;
        };
        let Some(m) = runtime::mirror() else {
            return false;
        };
        let Some(response) = m.client().take_response(request) else {
            return false;
        };
        let notice = match response.error_text() {
            None => ModalNotice { text: format!("{node} has your message"), warning: false },
            Some(error) => ModalNotice::warning(format!("message to {node} not delivered: {error}")),
        };
        self.step_message_note = Some((notice.text.clone(), std::time::Instant::now()));
        self.notice = Some(notice);
        self.step_message_sent = None;
        true
    }

    /// Drive every in-flight gate answer one step on the tick. True when one
    /// finished or made progress worth showing.
    fn poll_answerers(&mut self) -> bool {
        let mut changed = false;
        let mut any_done = false;
        for answerer in &mut self.answerers {
            match answerer.poll() {
                piw_gate::AnswerProgress::Pending => {}
                piw_gate::AnswerProgress::Accepted => {
                    self.notice = Some(ModalNotice::warning("answer accepted; the run continues".to_string()));
                    any_done = true;
                    changed = true;
                }
                piw_gate::AnswerProgress::Refused(message) => {
                    self.notice = Some(ModalNotice::warning(message));
                    any_done = true;
                    changed = true;
                }
            }
        }
        if any_done {
            self.answerers.clear();
        }
        changed
    }

    /// A chosen gate label whose "flow file" is a pi-workflows answer target
    /// (`piw-answer://<run>/<choice>`): answer it in place instead of starting
    /// a flow. The answer itself is a `GateAnswerer` polled on the tick.
    fn answer_mirror_gate(&mut self, run_id: &str, choice_label: &str, choice_key: &str) -> AcpxOutcome {
        let Some(m) = runtime::mirror() else {
            self.set_notice("no workflow server is running; answer there instead".to_string());
            return AcpxOutcome::Changed;
        };
        let Some(gate) = m.gate(run_id) else {
            self.set_notice("this run is not parked on a question the mirror can see".to_string());
            return AcpxOutcome::Changed;
        };
        let Some(index) = gate.choices.iter().position(|c| c.key == choice_key) else {
            self.set_notice(format!("choice `{choice_key}` is not one this run waits on"));
            return AcpxOutcome::Changed;
        };
        let answer = PiwGateAnswer::Choice {
            index,
            text: None,
        };
        self.answerers.push(GateAnswerer::new(
            std::sync::Arc::clone(m.client()),
            gate,
            answer,
        ));
        self.set_notice(format!("{choice_label}: answer sent"));
        AcpxOutcome::Changed
    }

    /// The decision gate of the mirrored run the run view is open on, when nobody has answered it yet.
    fn open_run_decision_gate(&self) -> Option<(String, piw_gate::PiwGate)> {
        let rv = self.run_view.as_ref()?;
        if rv.answered().is_some() {
            return None;
        }
        let m = runtime::mirror()?;
        let dir = &rv.run().summary.dir;
        if !mirror::is_mirror_dir(m.root(), dir) {
            return None;
        }
        let run_id = mirror::run_id_of_folder(dir)?;
        let gate = m.gate(&run_id)?;
        (gate.kind == piw_gate::GateKind::Decision).then_some((run_id, gate))
    }

    /// `d`, or 1-9 / Enter on a choice that needs text, opens the question view of the run's decision gate.
    /// Plain choices keep the run view's own confirm step. True when the view opened.
    fn try_open_decision(&mut self, key: &KeyEvent) -> bool {
        if key.kind == crossterm::event::KeyEventKind::Release || self.detail.is_focused() {
            return false;
        }
        let Some(rv) = self.run_view.as_ref() else {
            return false;
        };
        if rv.captures_keys() {
            return false;
        }
        let wanted = if key.code == KeyCode::Char('d') && key.modifiers.is_empty() {
            None
        } else {
            let Some(target) = rv.pending_gate_target(key) else {
                return false;
            };
            let Some(parsed) = piw_gate::parse_answer_target(&target) else {
                return false;
            };
            Some(parsed)
        };
        let Some((run_id, gate)) = self.open_run_decision_gate() else {
            return false;
        };
        let index = match &wanted {
            None => None,
            Some((target_run, choice_key)) => {
                if *target_run != run_id {
                    return false;
                }
                let Some(index) = gate.choices.iter().position(|c| &c.key == choice_key) else {
                    return false;
                };
                if gate.choices[index].text_input.is_none() {
                    return false;
                }
                Some(index)
            }
        };
        let Some(m) = runtime::mirror() else {
            return false;
        };
        let request = decision_request_for(&m, &gate);
        let mut flow = DecisionFlow::new(run_id, gate, request);
        if let Some(index) = index {
            flow.begin_choice(index);
        }
        self.decision = Some(flow);
        self.notice = None;
        true
    }

    fn apply_flow_outcome(&mut self, outcome: FlowOutcome, had_notice: bool) -> AcpxOutcome {
        match outcome {
            FlowOutcome::Unchanged if had_notice => AcpxOutcome::Changed,
            FlowOutcome::Unchanged => AcpxOutcome::Unchanged,
            FlowOutcome::Changed => AcpxOutcome::Changed,
            FlowOutcome::Close => {
                self.decision = None;
                AcpxOutcome::Changed
            }
            FlowOutcome::Send(request) => {
                match self.start_decision_answer(&request) {
                    Ok(()) => self.set_notice(format!("{}: answer sent", request.label)),
                    Err(message) => {
                        if let Some(flow) = self.decision.as_mut() {
                            flow.send_failed(message);
                        }
                    }
                }
                AcpxOutcome::Changed
            }
        }
    }

    /// Check a confirmed reply against the live gate and start sending it, once. The checks are on the gate
    /// as it is now, not as it was when the view opened, and the choice is matched by key.
    fn start_decision_answer(&mut self, request: &SendRequest) -> Result<(), String> {
        if self.decision_answer.is_some() {
            return Err("An answer is already being sent.".to_string());
        }
        let m = runtime::mirror().ok_or("no workflow server is running; answer there instead")?;
        let fresh = m
            .gate(&request.gate.run_id)
            .ok_or("This question is no longer waiting.")?;
        if fresh.request_id != request.gate.request_id || fresh.attempt_id != request.gate.attempt_id {
            return Err("This question changed while you were answering; open it again.".to_string());
        }
        let listed = m
            .client()
            .session(&fresh.session_id)
            .is_some_and(|session| piw_gate::is_pending_request(&session, &fresh));
        if !listed {
            return Err("The workflow server no longer lists this question as waiting.".to_string());
        }
        let index = fresh
            .choices
            .iter()
            .position(|c| c.key == request.choice_key)
            .ok_or("That choice is no longer offered.")?;
        let answer = PiwGateAnswer::Choice {
            index,
            text: request.text.clone(),
        };
        piw_gate::answer_request(&fresh, &answer, "probe-epoch", "probe-sub")?;
        self.decision_answer = Some(GateAnswerer::new(
            std::sync::Arc::clone(m.client()),
            fresh,
            answer,
        ));
        Ok(())
    }

    /// Tick: report the reply's result, then follow the live gate so a second question, or an answer from
    /// another surface, shows up in the open view.
    fn poll_decision(&mut self) -> bool {
        let mut changed = false;
        if let Some(answerer) = self.decision_answer.as_mut() {
            match answerer.poll() {
                piw_gate::AnswerProgress::Pending => {}
                piw_gate::AnswerProgress::Accepted => {
                    self.decision_answer = None;
                    self.decision = None;
                    self.notice = Some(ModalNotice::warning(
                        "answer accepted; the run continues".to_string(),
                    ));
                    changed = true;
                }
                piw_gate::AnswerProgress::Refused(message) => {
                    self.decision_answer = None;
                    if let Some(flow) = self.decision.as_mut() {
                        flow.send_failed(message.clone());
                    }
                    self.notice = Some(ModalNotice::warning(message));
                    changed = true;
                }
            }
        }
        let Some(m) = runtime::mirror() else {
            return changed;
        };
        let Some(flow) = self.decision.as_mut() else {
            return changed;
        };
        let live = m.gate(flow.run_id());
        let request = match &live {
            Some(gate) => decision_request_for(&m, gate),
            None => flow.request().clone(),
        };
        match flow.update(live.as_ref(), request) {
            Update::Unchanged => {}
            Update::Changed => changed = true,
            Update::Replaced(gate) => {
                let request = decision_request_for(&m, &gate);
                let next = DecisionFlow::replacing(flow, gate, request);
                self.decision = Some(next);
                self.notice = Some(ModalNotice::warning(
                    "a new question is waiting on this run".to_string(),
                ));
                changed = true;
            }
        }
        changed
    }

    fn handle_run_key(&mut self, key: &KeyEvent) -> AcpxOutcome {
        if self.try_open_decision(key) {
            return AcpxOutcome::Changed;
        }
        if let Some(outcome) = self.run_panel_key(key) {
            return outcome;
        }
        // `m` on a running agent step: open the message bar, or explain why it cannot take a message.
        // Elsewhere `m` is the graph, as `z` is.
        if key.code == KeyCode::Char('m')
            && key.modifiers.is_empty()
            && key.kind != KeyEventKind::Release
            && self.mode == Mode::Run
            && self
                .run_view
                .as_ref()
                .is_some_and(|rv| !rv.captures_keys() && !rv.graph_zoomed() && rv.running_agent_node().is_some())
        {
            if let Err(reason) = self.begin_step_message() {
                self.set_notice(reason.to_string());
            }
            return AcpxOutcome::Changed;
        }
        if self.in_hub
            && key.code == KeyCode::Char('a')
            && key.modifiers.is_empty()
            && key.kind != KeyEventKind::Release
            && !self.detail.is_focused()
            && self
                .run_view
                .as_ref()
                .is_some_and(|rv| !rv.captures_keys() && !rv.graph_zoomed())
        {
            self.ask_agent = true;
            return AcpxOutcome::Changed;
        }
        let Some(rv) = self.run_view.as_mut() else {
            self.detail.set_focused(false);
            self.mode = Mode::Ledger;
            return AcpxOutcome::Changed;
        };
        if key.kind == crossterm::event::KeyEventKind::Release {
            return AcpxOutcome::Unchanged;
        }
        if rv.graph_zoomed() {
            self.detail.set_focused(false);
        }
        let was_detail_zoomed = rv.detail_zoomed();
        let captures = rv.captures_keys();
        let has_detail = rv.detail_area().is_some();

        if !captures && matches!(key.code, KeyCode::Char('m' | 'z' | 'M' | 'Z')) {
            rv.handle_key(key);
            self.detail.set_focused(rv.detail_zoomed());
            return AcpxOutcome::Changed;
        }
        if !captures && matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            if rv.detail_zoomed() || rv.graph_zoomed() {
                return AcpxOutcome::Unchanged;
            }
            if has_detail {
                self.detail.set_focused(!self.detail.is_focused());
                return AcpxOutcome::Changed;
            }
            return AcpxOutcome::Unchanged;
        }

        if !captures && self.detail.is_focused() {
            match key.code {
                KeyCode::Char('j') | KeyCode::Down => {
                    return if self.detail.move_cursor(1) {
                        AcpxOutcome::Changed
                    } else {
                        AcpxOutcome::Unchanged
                    };
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    return if self.detail.move_cursor(-1) {
                        AcpxOutcome::Changed
                    } else {
                        AcpxOutcome::Unchanged
                    };
                }
                // gg: the first g waits for the second.
                KeyCode::Char('g') if !self.two_g.press(key.code) => {
                    return AcpxOutcome::Unchanged;
                }
                KeyCode::Home | KeyCode::Char('g') => {
                    return if self.detail.move_to_top() {
                        AcpxOutcome::Changed
                    } else {
                        AcpxOutcome::Unchanged
                    };
                }
                KeyCode::End | KeyCode::Char('G') => {
                    return if self.detail.move_to_bottom() {
                        AcpxOutcome::Changed
                    } else {
                        AcpxOutcome::Unchanged
                    };
                }
                KeyCode::PageDown => {
                    let step = self.detail.page_step();
                    return if self.detail.move_cursor(step) {
                        AcpxOutcome::Changed
                    } else {
                        AcpxOutcome::Unchanged
                    };
                }
                KeyCode::PageUp => {
                    let step = self.detail.page_step();
                    return if self.detail.move_cursor(-step) {
                        AcpxOutcome::Changed
                    } else {
                        AcpxOutcome::Unchanged
                    };
                }
                KeyCode::Enter if self.detail.cursor_agent().is_some() => return self.open_agent(),
                KeyCode::Enter | KeyCode::Char(' ') => {
                    // Enter on the step lists its agents, so the rest of its pane is the way into the step itself.
                    let step = rv.selected_step().filter(|_| key.code == KeyCode::Enter && rv.selected_has_agents());
                    return if self.detail.toggle_fold() || step.is_some_and(|idx| self.open_step_at(idx)) {
                        AcpxOutcome::Changed
                    } else {
                        AcpxOutcome::Unchanged
                    };
                }
                KeyCode::Char('v') => {
                    return if self.detail.toggle_visual() {
                        AcpxOutcome::Changed
                    } else {
                        AcpxOutcome::Unchanged
                    };
                }
                KeyCode::Char('y') => {
                    return match self.detail.copy_selection() {
                        Some(text) => AcpxOutcome::Copy(text),
                        None => AcpxOutcome::Unchanged,
                    };
                }
                KeyCode::Char('Y') => {
                    return match self.detail.copy_all() {
                        Some(text) => AcpxOutcome::Copy(text),
                        None => AcpxOutcome::Unchanged,
                    };
                }
                KeyCode::Esc => {
                    let had_range = self.detail.is_visual();
                    self.detail.handle_esc();
                    if had_range || !rv.detail_zoomed() {
                        return AcpxOutcome::Changed;
                    }
                }
                _ => return AcpxOutcome::Unchanged,
            }
        }

        match rv.handle_key(key) {
            RunOutcome::Unchanged => AcpxOutcome::Unchanged,
            RunOutcome::Changed => {
                if rv.detail_zoomed() != was_detail_zoomed {
                    self.detail.set_focused(rv.detail_zoomed());
                }
                AcpxOutcome::Changed
            }
            // Opened on this run alone: there is no list to go back to.
            RunOutcome::Back if self.run_only => {
                self.detail.set_focused(false);
                self.release_open_mirror_run();
                AcpxOutcome::Close
            }
            // Enter on a running step: its text, full screen, following what arrives.
            RunOutcome::FollowStep => {
                self.detail.set_focused(true);
                self.detail.move_to_bottom();
                AcpxOutcome::Changed
            }
            RunOutcome::FocusAgents => {
                self.detail.set_focused(true);
                self.detail.focus_agents();
                AcpxOutcome::Changed
            }
            RunOutcome::OpenLive(request) => AcpxOutcome::OpenLive(LiveOpen::Step(request)),
            RunOutcome::Back => {
                self.detail.set_focused(false);
                self.ledger_preview.clear_focus();
                self.mode = Mode::Ledger;
                self.run_view = None;
                self.inspector = None;
                self.release_open_mirror_run();
                self.rescan_runs();
                self.sync_ledger_preview();
                AcpxOutcome::Changed
            }
            RunOutcome::OpenStep(idx) => {
                if self.open_step_at(idx) {
                    AcpxOutcome::Changed
                } else {
                    AcpxOutcome::Unchanged
                }
            }
            RunOutcome::Replay(idx) => self.replay_step(idx),
            RunOutcome::Copy(text) => AcpxOutcome::Copy(text),
            RunOutcome::ScrollDetail(delta) => {
                if self.detail.scroll(delta) {
                    AcpxOutcome::Changed
                } else {
                    AcpxOutcome::Unchanged
                }
            }
            RunOutcome::Gate { choice, flow_file } => {
                // A pi-workflows gate answers in place instead of starting a
                // flow; the target is checked before any relative-path join.
                if let Some((run_id, choice_key)) = piw_gate::parse_answer_target(&flow_file) {
                    return self.answer_mirror_gate(&run_id, &choice, &choice_key);
                }
                let run = rv.run();
                // A relative flow file is beside the flow that declared it.
                let declared = PathBuf::from(&flow_file);
                let flow_file = match bundle::flow_path(&run.summary.dir).as_deref().and_then(Path::parent) {
                    Some(dir) if declared.is_relative() => dir.join(declared),
                    _ => declared,
                };
                let input_json = bundle::gate_input(run, &choice).to_string();
                // Back to the list, where the new run appears.
                self.set_notice(format!("{choice}: started {}", flow_file.display()));
                self.detail.set_focused(false);
                self.ledger_preview.clear_focus();
                self.mode = Mode::Ledger;
                self.run_view = None;
                self.sync_ledger_preview();
                AcpxOutcome::RunFlow { flow_file, input_json }
            }
        }
    }

    fn handle_step_key(&mut self, key: &KeyEvent) -> AcpxOutcome {
        let Some((step_idx, ins)) = self.inspector.as_mut() else {
            self.mode = Mode::Run;
            return AcpxOutcome::Changed;
        };
        let idx = *step_idx;
        match ins.handle_key(key) {
            InspectorOutcome::Unchanged => AcpxOutcome::Unchanged,
            InspectorOutcome::Changed => AcpxOutcome::Changed,
            InspectorOutcome::Back => {
                self.inspector = None;
                self.mode = Mode::Run;
                if let Some(rv) = self.run_view.as_mut() {
                    rv.select_step(idx);
                }
                AcpxOutcome::Changed
            }
            InspectorOutcome::Prev => {
                let target = idx.saturating_sub(1);
                if target != idx && self.open_step_at(target) {
                    AcpxOutcome::Changed
                } else {
                    AcpxOutcome::Unchanged
                }
            }
            InspectorOutcome::Next => {
                let total = self
                    .run_view
                    .as_ref()
                    .map_or(0, |rv| rv.run().steps.len());
                let max_idx = total.saturating_sub(1);
                let target = (idx + 1).min(max_idx);
                if target != idx && self.open_step_at(target) {
                    AcpxOutcome::Changed
                } else {
                    AcpxOutcome::Unchanged
                }
            }
            InspectorOutcome::Replay => self.replay_step(idx),
            InspectorOutcome::Copy(text) => AcpxOutcome::Copy(text),
        }
    }

    fn open_step_at(&mut self, idx: usize) -> bool {
        let Some(rv) = self.run_view.as_mut() else {
            return false;
        };
        let total = rv.run().steps.len();
        let Some(step) = rv.run().steps.get(idx).cloned() else {
            return false;
        };
        let node = rv
            .run()
            .flow
            .nodes
            .iter()
            .find(|n| n.id == step.node_id)
            .cloned();
        let run_dir = rv.run().summary.dir.clone();
        // A step that kept no response text has it in its session's event log.
        let events = step.conversation.as_ref().and_then(|conv| {
            let path = rv.run().session_events_path(&conv.session_id)?;
            Some((path.to_path_buf(), conv.event_start_seq, conv.event_end_seq))
        });
        rv.select_step(idx);
        let mut inspector = InspectorState::with_core_tabs(&run_dir, step, node, (idx + 1, total));
        if let Some((path, start, end)) = events {
            inspector.fill_response_from(&path, start, end);
        }
        self.inspector = Some((idx, inspector));
        self.mode = Mode::Step;
        true
    }

    fn replay_step(&mut self, idx: usize) -> AcpxOutcome {
        let Some(rv) = self.run_view.as_ref() else {
            return AcpxOutcome::Unchanged;
        };
        let run = rv.run();
        let Some(step) = run.steps.get(idx) else {
            self.set_notice("no event log for this step".to_string());
            return AcpxOutcome::Changed;
        };
        let Some(conv) = step.conversation.as_ref() else {
            self.set_notice("no event log for this step".to_string());
            return AcpxOutcome::Changed;
        };
        let Some(events_path) = run.session_events_path(&conv.session_id) else {
            self.set_notice("no event log for this step".to_string());
            return AcpxOutcome::Changed;
        };
        let title = format!("{} › {}", run.summary.title, step.node_id);
        AcpxOutcome::Replay(ReplayRequest {
            events_path: events_path.to_path_buf(),
            range: Some((conv.event_start_seq, conv.event_end_seq)),
            session_id: conv.session_id.clone(),
            title,
        })
    }

    fn title_text(&self) -> String {
        // The pop-up lists pi-workflows runs too, not only acpx flows, so it is titled "runs".
        let raw = match self.mode {
            Mode::Ledger if self.ledger.tab() == LedgerTab::Sessions => "sessions".to_string(),
            Mode::Ledger => "all runs".to_string(),
            Mode::Run => match self.run_view.as_ref() {
                Some(rv) => format!("runs › {}", rv.run().summary.title),
                None => "runs".to_string(),
            },
            Mode::Step => match (self.run_view.as_ref(), self.inspector.as_ref()) {
                (Some(rv), Some((idx, _))) => {
                    let run_title = &rv.run().summary.title;
                    let node_id = rv
                        .run()
                        .steps
                        .get(*idx)
                        .map_or("?", |s| s.node_id.as_str());
                    format!("runs › {run_title} › {node_id}")
                }
                _ => "runs".to_string(),
            },
        };
        truncate_str(&raw, MAX_TITLE_WIDTH)
    }

    fn active_shortcut_labels(&self) -> Vec<&'static str> {
        if self.help_open {
            return vec!["j/k scroll", "Esc close"];
        }
        if self.decision.is_some() {
            return vec!["1-9 choose", "Enter select", "Tab next", "j/k scroll", "Esc close"];
        }
        if self.menu.is_some() {
            return vec!["\u{21B5} choose", "Esc close"];
        }
        if self.mode == Mode::Run && self.panels.popup_open() {
            return vec!["Space change", "Esc close"];
        }
        if self.step_message.is_some() {
            return vec!["Enter send", "Esc cancel"];
        }
        let can_message = self.step_message_target().is_ok();
        let mut labels = match self.mode {
            Mode::Ledger => self.ledger.lines_shortcuts(),
            Mode::Run => {
                let captures = self.run_view.as_ref().is_some_and(|rv| rv.captures_keys());
                if let Some(rv) = self.run_view.as_ref().filter(|rv| rv.graph_zoomed()) {
                    rv.shortcuts()
                } else if self.detail.is_focused() && !captures {
                    let mut labels = vec![
                        "j/k line",
                        "gg top",
                        "G end, follow",
                        "v range",
                        "y copy",
                        "Y all",
                        "Esc tree",
                    ];
                    if self.detail.cursor_agent().is_some() {
                        labels.insert(0, "Enter open agent");
                    }
                    if self.detail.cursor_on_tool() {
                        labels.insert(1, "Enter/Space expand");
                    }
                    if can_message {
                        labels.insert(0, "m message");
                    }
                    labels
                } else {
                    let mut labels = self.run_view.as_ref().map_or_else(Vec::new, |rv| rv.shortcuts());
                    if !captures && self.detail_rect.is_some() {
                        labels.insert(1, "Tab line copy");
                    }
                    if !captures && self.open_run_decision_gate().is_some() {
                        labels.insert(1, "d question");
                    }
                    if can_message {
                        labels.insert(1, "m message");
                    }
                    labels
                }
            }
            Mode::Step => self
                .inspector
                .as_ref()
                .map_or_else(Vec::new, |(_, ins)| ins.shortcuts()),
        };
        if !labels.contains(&"g menu") && self.menu_items().is_some() {
            labels.push("g menu");
        }
        labels
    }
}

/// What the list shows for one run beyond its summary. Reads the run folder.
fn row_extra(summary: &RunSummary) -> RowExtra {
    let Ok(run) = bundle::load_run(&summary.dir) else { return RowExtra::default() };
    let steps = bundle::step_settings(&summary.dir);
    let nodes = bundle::node_settings(&summary.dir);
    // The agent that did the most recent agent step, else the first one the flow declares.
    let agents = run
        .steps
        .iter()
        .rev()
        .filter_map(|step| steps.get(&step.attempt_id))
        .chain(run.flow.nodes.iter().filter_map(|node| nodes.get(&node.id)))
        .map(bundle::AgentSettings::label)
        .find(|label| !label.is_empty())
        .unwrap_or_default();
    RowExtra {
        rail: run.flow.nodes.iter().map(|node| run.node_state(&node.id)).collect(),
        executed: Some(
            run.steps
                .iter()
                .map(|step| (step.node_id.clone(), step.outcome))
                .collect(),
        ),
        agents,
        stalled: false,
        question: (run.summary.status == bundle::RunStatus::Waiting).then(|| run.summary.status_detail.clone()).flatten(),
        answers: parse_gate_answer(&run.input),
        flow_path: bundle::flow_path(&summary.dir),
        record_ids: bundle::session_record_ids(&summary.dir),
    }
}

/// The gate's question as the live session holds it now. Large artifacts load in the background, so this
/// answers Pending until they are in; the caller asks again on the next tick.
fn decision_request_for(m: &mirror::PiwMirror, gate: &piw_gate::PiwGate) -> piw_gate::DecisionRequest {
    let client = m.client();
    match client.session(&gate.session_id) {
        Some(session) => piw_gate::decision_request(&session, gate, &mut |reference| {
            client.content(&gate.run_id, reference)
        }),
        None => piw_gate::DecisionRequest::Pending,
    }
}

fn parse_gate_answer(input: &serde_json::Value) -> Option<GateAnswer> {
    let gate = input.get("gate")?.as_object()?;
    let run_id = gate.get("runId")?.as_str()?;
    if run_id.is_empty() {
        return None;
    }
    let choice = gate
        .get("choice")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    Some(GateAnswer {
        run_id: run_id.to_string(),
        choice,
    })
}

fn read_run_answers(dir: &Path) -> Option<GateAnswer> {
    let text = std::fs::read_to_string(dir.join("projections").join("run.json")).ok()?;
    let val = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    let input = val.get("input")?;
    parse_gate_answer(input)
}

fn session_replay(s: SessionSummary) -> ReplayRequest {
    ReplayRequest {
        events_path: s.stream_path,
        range: None,
        session_id: s.acp_session_id,
        title: format!("acpx · {}", s.title),
    }
}

pub fn render_acpx_modal(
    buf: &mut Buffer,
    full_area: Rect,
    state: &mut AcpxModalState,
    compact: bool,
) {
    if full_area.width == 0 || full_area.height == 0 {
        return;
    }
    let theme = Theme::current();
    let sizing = ModalSizing {
        width_pct: 1.0,
        max_width: u16::MAX,
        min_width: 44,
        v_margin: 0,
        h_pad: 2,
        v_pad: 0,
        footer_lines: 2,
    }
    .with_compact(compact);

    let now = now_ms();
    let mut title = state.title_text();
    let facts = state
        .run_view
        .as_ref()
        .filter(|_| state.mode == Mode::Run && state.panels.is_on(RUN_PANEL_DETAILS))
        .map(|run| run.header_facts(now));
    // The title has the top row to itself, one column in from each edge.
    let title_width = usize::from(full_area.width.saturating_sub(2));
    let overflow_facts = facts
        .as_deref()
        .filter(|facts| title.width() + 3 + facts.width() > title_width);
    if let Some(facts) = facts.as_deref().filter(|_| overflow_facts.is_none()) {
        title.push_str(" · ");
        title.push_str(facts);
    } else if state.mode == Mode::Run {
        title = truncate_str(&title, title_width);
    }
    let labels = state.active_shortcut_labels();
    let shortcuts: Vec<Shortcut<'_>> = labels
        .iter()
        .map(|label| Shortcut {
            label,
            clickable: false,
            id: 0,
        })
        .collect();

    let config = ModalWindowConfig {
        title: &title,
        tabs: None,
        shortcuts: &shortcuts,
        sizing,
        fold_info: None,
    };

    // Nothing of the screen behind may show around the frame.
    let blank = Style::default().fg(theme.text_primary).bg(theme.bg_base);
    for y in full_area.y..full_area.y + full_area.height {
        buf.set_stringn(full_area.x, y, " ".repeat(full_area.width as usize), full_area.width as usize, blank);
    }
    // No frame around the screen: a title row, the panels, and one row of keys.
    let Some(ModalContentArea { content, .. }) =
        modal_window::render_frameless_window(buf, full_area, &mut state.window, &config, &theme)
    else {
        return;
    };

    if content.height < 4 || content.width < 20 {
        return;
    }

    state.detail_rect = None;
    if state.help_open {
        let (title, keys) = state.help_keys();
        panels::render_help(buf, content, title, &keys, &mut state.help_scroll, &theme);
    } else {
        match state.mode {
            Mode::Ledger => state.ledger.lines_render(buf, content, &theme, now),
            Mode::Run => {
                let panels_on = state.run_panels_on();
                if let Some(rv) = state.run_view.as_mut() {
                    rv.set_panels(panels_on);
                    rv.render_body(buf, content, &theme, now, overflow_facts);
                    if let Some(area) = rv.detail_area() {
                        let area = area.intersection(content);
                        state.detail.set_answered(rv.answered());
                        state.detail.render(buf, area, rv.run(), &rv.detail_target(), &theme, now);
                        state.detail_rect = Some(area);
                    } else {
                        state.detail.set_focused(false);
                    }
                }
            }
            Mode::Step => {
                if let Some((_, ins)) = state.inspector.as_mut() {
                    ins.render(buf, content, &theme, now);
                }
            }
        }
    }

    if !state.help_open
        && let Some(flow) = state.decision.as_mut()
    {
        let area = Rect::new(content.x, content.y, content.width, content.height - 1);
        flow.render(buf, area, &theme);
        // The question covers the run view; its last row would otherwise still show the
        // run view's bottom line (gate choices with piw-answer targets) under the notice.
        let width = content.width as usize;
        let blank = Style::default().fg(theme.text_primary).bg(theme.bg_base);
        buf.set_stringn(content.x, content.y + content.height - 1, " ".repeat(width), width, blank);
    }

    if !state.help_open
        && state.decision.is_none()
        && let Some(menu) = state.menu.as_ref()
    {
        menu.render(buf, content, &theme);
    }

    if !state.help_open && state.decision.is_none() && state.mode == Mode::Run {
        state.panels.render_popup(buf, content, &theme);
    }

    if let Some(bar) = state.step_message.as_ref() {
        render_step_message_bar(buf, content, bar, &theme);
    } else if let Some(notice) = state.notice.as_ref() {
        render_notice_row(buf, content, notice, &theme);
    }
}

/// The `m` prompt bar on the content's last row: `message <step> ❯ text▏` with its keys at the right.
fn render_step_message_bar(buf: &mut Buffer, content: Rect, bar: &StepMessageBar, theme: &Theme) {
    if content.height == 0 || content.width == 0 {
        return;
    }
    let y = content.y + content.height - 1;
    let width = content.width as usize;
    let base = Style::default().fg(theme.text_primary).bg(theme.bg_dark);
    buf.set_stringn(content.x, y, " ".repeat(width), width, base);
    let label = format!("message {} ❯ ", bar.node_id);
    let keys = "  Enter send · Esc cancel";
    let room = width.saturating_sub(label.width() + keys.width() + 1);
    // The end of a long message stays in view, where the cursor is.
    let shown: String = {
        let mut tail: Vec<char> = Vec::new();
        let mut used = 0;
        for ch in bar.text.chars().rev() {
            let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + w > room {
                break;
            }
            used += w;
            tail.push(ch);
        }
        tail.into_iter().rev().collect()
    };
    let line = Line::from(vec![
        Span::styled(label, base.fg(theme.accent_user).add_modifier(Modifier::BOLD)),
        Span::styled(shown, base),
        Span::styled("▏", base.fg(theme.accent_user)),
        Span::styled(keys, base.fg(theme.gray)),
    ]);
    buf.set_line(content.x, y, &line, content.width);
}

fn render_notice_row(buf: &mut Buffer, content: Rect, notice: &ModalNotice, theme: &Theme) {
    if content.height == 0 || content.width == 0 {
        return;
    }
    let y = content.y + content.height - 1;
    let row_rect = Rect::new(content.x, y, content.width, 1);
    let (style, text) = if notice.warning {
        (
            Style::default().fg(theme.warning).add_modifier(Modifier::BOLD),
            format!("! {}", notice.text),
        )
    } else {
        (Style::default().fg(theme.text_primary), notice.text.clone())
    };
    let style = style.bg(theme.bg_base);
    // Overwrite the whole row: a short notice must not leave the tail of what was drawn before.
    let width = content.width as usize;
    buf.set_stringn(content.x, y, " ".repeat(width), width, style);
    buf.set_style(row_rect, style);
    let text = truncate_str(&text, content.width as usize);
    let line = Line::from(Span::styled(text, style));
    buf.set_line(content.x, y, &line, content.width);
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PreviewIdentity {
    None,
    WaitingGroup {
        label: String,
        count: usize,
    },
    Run {
        run_id: String,
        updated_ms: i64,
        finished_group: bool,
        answered: Option<String>,
        stalled: bool,
    },
}

impl PreviewIdentity {
    fn same_target(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::WaitingGroup { label: a, .. },
                Self::WaitingGroup { label: b, .. },
            ) => a == b,
            (Self::Run { run_id: a, .. }, Self::Run { run_id: b, .. }) => a == b,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewLineKind {
    Title,
    Badge,
    Section,
    Body,
    Diagnostic,
    Muted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PreviewLine {
    text: String,
    kind: PreviewLineKind,
}

impl PreviewLine {
    fn new(kind: PreviewLineKind, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind,
        }
    }
}

/// Compact read-only preview state for the opening Flows ledger screen.
/// Owns logical unwrapped lines for copy and independent cursor/range/scroll state.
struct LedgerPreviewState {
    identity: PreviewIdentity,
    lines: Vec<PreviewLine>,
    focused: bool,
    cursor: usize,
    visual_anchor: Option<usize>,
    scroll: usize,
    max_scroll: usize,
    last_viewport_height: usize,
}

impl LedgerPreviewState {
    fn new() -> Self {
        Self {
            identity: PreviewIdentity::None,
            lines: Vec::new(),
            focused: false,
            cursor: 0,
            visual_anchor: None,
            scroll: 0,
            max_scroll: 0,
            last_viewport_height: 0,
        }
    }

    fn has_content(&self) -> bool {
        !self.lines.is_empty()
    }

    fn is_focused(&self) -> bool {
        self.focused
    }

    #[cfg(test)]
    fn is_visual(&self) -> bool {
        self.visual_anchor.is_some()
    }

    #[cfg(test)]
    fn lines_text(&self) -> Vec<&str> {
        self.lines.iter().map(|line| line.text.as_str()).collect()
    }

    fn set_focused(&mut self, focused: bool) {
        if focused && self.lines.is_empty() {
            self.focused = false;
            self.visual_anchor = None;
            return;
        }
        self.focused = focused;
        if !focused {
            self.visual_anchor = None;
        } else {
            self.cursor = self.cursor.min(self.lines.len().saturating_sub(1));
        }
    }

    fn clear_focus(&mut self) {
        self.focused = false;
        self.visual_anchor = None;
    }

    fn sync(&mut self, identity: PreviewIdentity, lines: Vec<PreviewLine>) {
        if self.identity == identity {
            return;
        }
        let same_target = self.identity.same_target(&identity);
        self.identity = identity;
        self.lines = lines;
        // Always drop any active visual range when content changes so stale lines cannot be copied.
        self.visual_anchor = None;
        if !same_target || self.lines.is_empty() {
            self.focused = false;
            self.cursor = 0;
            self.scroll = 0;
            self.max_scroll = 0;
        } else {
            self.cursor = self.cursor.min(self.lines.len().saturating_sub(1));
            self.max_scroll = self.max_scroll.min(self.lines.len().saturating_sub(1));
            self.scroll = self.scroll.min(self.max_scroll);
        }
    }

    fn page_step(&self) -> isize {
        self.last_viewport_height.saturating_sub(2).max(1) as isize
    }

    fn move_cursor(&mut self, delta: isize) -> bool {
        if self.lines.is_empty() {
            return false;
        }
        let max_idx = self.lines.len().saturating_sub(1);
        let next = if delta >= 0 {
            self.cursor.saturating_add(delta as usize).min(max_idx)
        } else {
            self.cursor.saturating_sub(delta.unsigned_abs())
        };
        if next == self.cursor {
            return false;
        }
        self.cursor = next;
        true
    }

    fn jump_start(&mut self) -> bool {
        if self.lines.is_empty() || self.cursor == 0 {
            return false;
        }
        self.cursor = 0;
        true
    }

    fn jump_end(&mut self) -> bool {
        if self.lines.is_empty() {
            return false;
        }
        let last = self.lines.len().saturating_sub(1);
        if self.cursor == last {
            return false;
        }
        self.cursor = last;
        true
    }

    fn toggle_visual(&mut self) -> bool {
        if self.lines.is_empty() {
            return false;
        }
        if self.visual_anchor.is_some() {
            self.visual_anchor = None;
        } else {
            self.visual_anchor = Some(self.cursor);
        }
        true
    }

    fn selected_range(&self) -> Option<(usize, usize)> {
        self.visual_anchor
            .map(|anchor| (anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    fn copy_selection(&self) -> Option<String> {
        if self.lines.is_empty() {
            return None;
        }
        let max_idx = self.lines.len().saturating_sub(1);
        let (lo, hi) = self
            .selected_range()
            .unwrap_or((self.cursor, self.cursor));
        let lo = lo.min(max_idx);
        let hi = hi.min(max_idx);
        let joined = self.lines[lo..=hi]
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        Some(joined)
    }

    fn copy_all(&self) -> Option<String> {
        if self.lines.is_empty() {
            return None;
        }
        let joined = self
            .lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        Some(joined)
    }

    fn handle_esc(&mut self) -> bool {
        if self.visual_anchor.is_some() {
            self.visual_anchor = None;
            return true;
        }
        if self.focused {
            self.focused = false;
            return true;
        }
        false
    }

    fn scroll(&mut self, delta: isize) -> bool {
        if self.lines.is_empty() {
            return false;
        }
        let cap = if self.last_viewport_height > 0 {
            self.max_scroll
        } else {
            self.lines.len().saturating_sub(1)
        };
        let next = if delta >= 0 {
            self.scroll.saturating_add(delta as usize).min(cap)
        } else {
            self.scroll.saturating_sub(delta.unsigned_abs())
        };
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        true
    }

    fn inline_lines(&self) -> Vec<self::ledger::InlinePreviewLine> {
        let range = self.selected_range();
        self.lines
            .iter()
            .enumerate()
            .map(|(idx, line)| self::ledger::InlinePreviewLine {
                text: line.text.clone(),
                cursor: self.focused && idx == self.cursor,
                selected: self.focused
                    && range.is_some_and(|(lo, hi)| idx >= lo && idx <= hi),
            })
            .collect()
    }

    fn render(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        if area.width == 0 || area.height == 0 {
            return;
        }

        let header_style = if self.focused {
            Style::default()
                .fg(theme.warning)
                .bg(theme.bg_base)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.gray_dim).bg(theme.bg_base)
        };
        let header_text = if self.focused {
            if self.visual_anchor.is_some() {
                "PREVIEW · focused · visual"
            } else {
                "PREVIEW · focused"
            }
        } else {
            "PREVIEW · Tab to focus"
        };
        let header = truncate_str(header_text, area.width as usize);
        buf.set_stringn(area.x, area.y, header, area.width as usize, header_style);

        let body_height = area.height.saturating_sub(1) as usize;
        if body_height == 0 {
            self.last_viewport_height = 0;
            self.max_scroll = 0;
            return;
        }
        self.last_viewport_height = body_height;

        let text_width = (area.width as usize).saturating_sub(2).max(1);
        let mut display_rows: Vec<(usize, bool, String)> = Vec::new();
        for (logical_idx, line) in self.lines.iter().enumerate() {
            for (wrap_idx, chunk) in wrap_display_line(&line.text, text_width)
                .into_iter()
                .enumerate()
            {
                display_rows.push((logical_idx, wrap_idx == 0, chunk));
            }
        }

        let total_rows = display_rows.len();
        self.max_scroll = total_rows.saturating_sub(body_height);
        if self.focused {
            let mut cursor_first = None;
            let mut cursor_last = None;
            for (row_idx, (logical_idx, _, _)) in display_rows.iter().enumerate() {
                if *logical_idx == self.cursor {
                    if cursor_first.is_none() {
                        cursor_first = Some(row_idx);
                    }
                    cursor_last = Some(row_idx);
                }
            }
            if let (Some(first), Some(last)) = (cursor_first, cursor_last) {
                if first < self.scroll {
                    self.scroll = first;
                } else if last >= self.scroll + body_height {
                    self.scroll = last.saturating_add(1).saturating_sub(body_height);
                }
            }
        }
        self.scroll = self.scroll.min(self.max_scroll);

        let range = self.selected_range();
        let blank_style = Style::default().fg(theme.text_primary).bg(theme.bg_base);
        for row_offset in 0..body_height {
            let y = area.y + 1 + row_offset as u16;
            let Some((logical_idx, is_first, text)) = display_rows.get(self.scroll + row_offset)
            else {
                buf.set_stringn(
                    area.x,
                    y,
                    " ".repeat(area.width as usize),
                    area.width as usize,
                    blank_style,
                );
                continue;
            };
            let is_cursor = self.focused && *logical_idx == self.cursor;
            let is_selected = self.focused
                && range.is_some_and(|(lo, hi)| *logical_idx >= lo && *logical_idx <= hi);
            let kind = self
                .lines
                .get(*logical_idx)
                .map_or(PreviewLineKind::Body, |line| line.kind);

            let mut line_style = match kind {
                PreviewLineKind::Title => Style::default()
                    .fg(theme.text_primary)
                    .bg(theme.bg_base)
                    .add_modifier(Modifier::BOLD),
                PreviewLineKind::Badge => Style::default().fg(theme.warning).bg(theme.bg_base),
                PreviewLineKind::Section => Style::default()
                    .fg(theme.gray_dim)
                    .bg(theme.bg_base)
                    .add_modifier(Modifier::BOLD),
                PreviewLineKind::Body => Style::default().fg(theme.text_primary).bg(theme.bg_base),
                PreviewLineKind::Diagnostic => Style::default().fg(theme.warning).bg(theme.bg_base),
                PreviewLineKind::Muted => Style::default().fg(theme.gray).bg(theme.bg_base),
            };
            if is_cursor || is_selected {
                line_style = line_style.add_modifier(Modifier::REVERSED);
            }

            let gutter = if is_cursor && *is_first {
                "▸ "
            } else if is_selected {
                "▎ "
            } else {
                "  "
            };
            let gutter_style = if is_cursor || is_selected {
                Style::default()
                    .fg(theme.warning)
                    .bg(theme.bg_base)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.gray_dim).bg(theme.bg_base)
            };

            let gutter_w = area.width.min(2);
            buf.set_stringn(area.x, y, gutter, gutter_w as usize, gutter_style);
            if area.width > 2 {
                let text_x = area.x + 2;
                let avail = (area.width - 2) as usize;
                buf.set_stringn(text_x, y, text, avail, line_style);
                let drawn = text.width().min(avail);
                if drawn < avail {
                    let pad_x = text_x + drawn as u16;
                    let pad_w = avail - drawn;
                    buf.set_stringn(pad_x, y, " ".repeat(pad_w), pad_w, line_style);
                }
            }
        }
    }
}

pub(super) fn wrap_display_line(text: &str, max_width: usize) -> Vec<String> {
    if max_width == 0 || text.is_empty() {
        return vec![String::new()];
    }
    let mut rows = detail::wrap(text, max_width);
    if rows.is_empty() {
        rows.push(String::new());
    }
    rows
}

fn build_waiting_group_preview_lines(label: &str, count: usize) -> Vec<PreviewLine> {
    let summary = if count == 1 {
        "1 gate is waiting for input.".to_string()
    } else {
        format!("{count} separate gates are waiting for input.")
    };
    vec![
        PreviewLine::new(PreviewLineKind::Title, format!("{label} · {count} waiting")),
        PreviewLine::new(PreviewLineKind::Body, summary),
        PreviewLine::new(
            PreviewLineKind::Muted,
            "Press Space or Enter to expand and inspect each gate.",
        ),
    ]
}

fn build_run_preview_lines(
    summary: &RunSummary,
    run: Option<&Run>,
    finished_group: bool,
    answered: Option<&str>,
    stalled: bool,
    extra_question: Option<&str>,
) -> Vec<PreviewLine> {
    let title = if !summary.title.trim().is_empty() {
        summary.title.trim()
    } else {
        summary.flow_name.trim()
    };

    let cancelled = run.is_some_and(is_run_cancelled);

    let status_label = if let Some(choice) = answered {
        format!("Answered: {choice}")
    } else if cancelled {
        "Cancelled".to_string()
    } else {
        match summary.status {
            bundle::RunStatus::Waiting => "Waiting for input".to_string(),
            bundle::RunStatus::Running => {
                if stalled {
                    "Running (stalled)".to_string()
                } else {
                    "Running".to_string()
                }
            }
            bundle::RunStatus::Completed => "Completed".to_string(),
            bundle::RunStatus::Failed => "Failed".to_string(),
            bundle::RunStatus::TimedOut => "Timed out".to_string(),
            bundle::RunStatus::Unknown => "Unknown".to_string(),
        }
    };

    let mut lines = vec![PreviewLine::new(
        PreviewLineKind::Title,
        format!("{title} · {status_label}"),
    )];
    if finished_group {
        lines.push(PreviewLine::new(
            PreviewLineKind::Badge,
            "Latest run in finished group (Space to expand)",
        ));
    }

    let Some(run) = run else {
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "Run details unavailable on disk.",
        ));
        return lines;
    };

    if let Some(choice) = answered {
        lines.push(PreviewLine::new(
            PreviewLineKind::Body,
            format!("Recorded answer: {choice}"),
        ));
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "Continuation recorded; no input requested.",
        ));
    } else if cancelled {
        if let Some(step) = run.steps.iter().rev().find(|s| {
            crate::acpx::step_digest::effective_outcome(s) == bundle::Outcome::Cancelled
        }) {
            lines.push(PreviewLine::new(
                PreviewLineKind::Body,
                format!("Cancelled at {}", step.attempt_id),
            ));
            for diag in step_diagnostic_lines(step) {
                lines.push(PreviewLine::new(PreviewLineKind::Diagnostic, diag));
            }
        } else {
            lines.push(PreviewLine::new(
                PreviewLineKind::Body,
                "Run was cancelled.",
            ));
        }
    } else {
        match run.summary.status {
            bundle::RunStatus::Waiting => {
                if let Some(question) = waiting_step_question(run, extra_question) {
                    let q_lines = non_empty_trimmed_lines(&question, 4);
                    if let Some((first, rest)) = q_lines.split_first() {
                        lines.push(PreviewLine::new(
                            PreviewLineKind::Body,
                            format!("Question: {first}"),
                        ));
                        for cont in rest {
                            lines.push(PreviewLine::new(PreviewLineKind::Body, cont.clone()));
                        }
                    } else {
                        lines.push(PreviewLine::new(
                            PreviewLineKind::Muted,
                            "Question: no saved gate question recorded",
                        ));
                    }
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Question: no saved gate question recorded",
                    ));
                }

                let choices = bundle::gate_choices(run);
                if choices.is_empty() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Choices: none recorded",
                    ));
                } else {
                    let labels: Vec<&str> = choices.iter().map(|(label, _)| label.as_str()).collect();
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Choices: {}", labels.join(", ")),
                    ));
                }
            }
            bundle::RunStatus::Running => {
                if let Some(node) = run
                    .summary
                    .current_node
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Current step: {node}"),
                    ));
                } else if let Some(last) = run.steps.last() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Body,
                        format!("Latest step: {}", last.node_id),
                    ));
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Current step: not yet recorded",
                    ));
                }
                if stalled {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Badge,
                        "Stalled: no recent progress recorded",
                    ));
                }
                if let Some(detail) = run
                    .summary
                    .status_detail
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    lines.push(PreviewLine::new(PreviewLineKind::Muted, detail));
                }
            }
            bundle::RunStatus::Failed | bundle::RunStatus::TimedOut => {
                append_failure_evidence(&mut lines, run);
            }
            bundle::RunStatus::Completed => {
                let result_lines = completed_result_lines(run);
                if result_lines.is_empty() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Result: no saved result recorded",
                    ));
                } else {
                    lines.push(PreviewLine::new(PreviewLineKind::Section, "Result"));
                    for line in result_lines {
                        lines.push(PreviewLine::new(PreviewLineKind::Body, line));
                    }
                }
            }
            bundle::RunStatus::Unknown => {
                if let Some(detail) = run
                    .summary
                    .status_detail
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    lines.push(PreviewLine::new(PreviewLineKind::Body, detail));
                } else {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "No status evidence recorded.",
                    ));
                }
            }
        }
    }

    lines.push(PreviewLine::new(PreviewLineKind::Section, "Executed path"));
    if run.steps.is_empty() {
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "No steps executed yet",
        ));
    } else {
        lines.extend(build_executed_step_table_lines(run));
    }

    lines
}

/// A run shows as Cancelled only on concrete saved evidence: it stopped on a cancelled step.
/// Running, waiting and completed runs keep their status (an earlier cancelled attempt or the word
/// "cancel" in `status_detail` is not evidence), and so does a run whose last step did not cancel.
fn is_run_cancelled(run: &Run) -> bool {
    if matches!(
        run.summary.status,
        bundle::RunStatus::Running | bundle::RunStatus::Waiting | bundle::RunStatus::Completed
    ) {
        return false;
    }
    run.steps.last().is_some_and(|step| {
        crate::acpx::step_digest::effective_outcome(step) == bundle::Outcome::Cancelled
    })
}

fn append_failure_evidence(lines: &mut Vec<PreviewLine>, run: &Run) {
    let failed_step = run.steps.iter().rev().find(|step| {
        matches!(
            crate::acpx::step_digest::effective_outcome(step),
            bundle::Outcome::Failed | bundle::Outcome::TimedOut
        )
    });

    if let Some(step) = failed_step {
        let outcome = crate::acpx::step_digest::effective_outcome(step);
        let verb = if outcome == bundle::Outcome::TimedOut {
            "Timed out at"
        } else {
            "Failed at"
        };
        let attempt = if !step.attempt_id.trim().is_empty() {
            step.attempt_id.as_str()
        } else {
            step.node_id.as_str()
        };
        let header = match crate::acpx::step_digest::non_zero_exit_code(step) {
            Some(code) => format!("{verb} {attempt} (exit {code})"),
            None => format!("{verb} {attempt}"),
        };
        lines.push(PreviewLine::new(PreviewLineKind::Body, header));

        let diag_lines = step_diagnostic_lines(step);
        if diag_lines.is_empty() {
            if let Some(err) = run.summary.error.as_deref() {
                let err_lines = diagnostic_lines_from_text(err, 4);
                if err_lines.is_empty() {
                    lines.push(PreviewLine::new(
                        PreviewLineKind::Muted,
                        "Diagnostic: no saved diagnostic recorded",
                    ));
                } else {
                    for diag in err_lines {
                        lines.push(PreviewLine::new(PreviewLineKind::Diagnostic, diag));
                    }
                }
            } else {
                lines.push(PreviewLine::new(
                    PreviewLineKind::Muted,
                    "Diagnostic: no saved diagnostic recorded",
                ));
            }
        } else {
            for diag in diag_lines {
                lines.push(PreviewLine::new(PreviewLineKind::Diagnostic, diag));
            }
        }
        return;
    }

    let node = run
        .summary
        .current_node
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(run.flow.name.as_str());
    let verb = if run.summary.status == bundle::RunStatus::TimedOut {
        "Timed out at"
    } else {
        "Failed at"
    };
    lines.push(PreviewLine::new(
        PreviewLineKind::Body,
        format!("{verb} {node}"),
    ));
    if let Some(err) = run.summary.error.as_deref() {
        let err_lines = diagnostic_lines_from_text(err, 4);
        if err_lines.is_empty() {
            lines.push(PreviewLine::new(
                PreviewLineKind::Muted,
                "Diagnostic: no saved diagnostic recorded",
            ));
        } else {
            for diag in err_lines {
                lines.push(PreviewLine::new(PreviewLineKind::Diagnostic, diag));
            }
        }
    } else {
        lines.push(PreviewLine::new(
            PreviewLineKind::Muted,
            "Diagnostic: no saved diagnostic recorded",
        ));
    }
}

fn step_diagnostic_lines(step: &bundle::Step) -> Vec<String> {
    const MAX_DIAGNOSTIC_LINES: usize = 4;
    let error = step
        .error
        .as_deref()
        .or_else(|| step.output.get("error").and_then(serde_json::Value::as_str));
    let stderr = step.output.get("stderr").and_then(serde_json::Value::as_str);
    let output_tail = step
        .output
        .get("outputTail")
        .or_else(|| step.output.get("output_tail"))
        .or_else(|| step.output.get("tail"))
        .or_else(|| step.output.get("message"))
        .and_then(serde_json::Value::as_str)
        .or(step.raw_text.as_deref());
    let stdout = step.output.get("stdout").and_then(serde_json::Value::as_str);

    // A one-line step error is a summary ("command failed"); captured multi-line output is the
    // evidence (compiler diagnostics), so it is shown instead when both exist.
    let is_multiline = |text: &str| text.lines().filter(|l| !l.trim().is_empty()).count() > 1;
    if error.is_some_and(|e| !e.trim().is_empty() && !is_multiline(e))
        && let Some(evidence) = [stderr, output_tail, stdout]
            .into_iter()
            .flatten()
            .find(|text| is_multiline(text))
    {
        return diagnostic_lines_from_text(evidence, MAX_DIAGNOSTIC_LINES);
    }

    for source in [error, stderr, output_tail, stdout].into_iter().flatten() {
        let lines = diagnostic_lines_from_text(source, MAX_DIAGNOSTIC_LINES);
        if !lines.is_empty() {
            return lines;
        }
    }
    Vec::new()
}

/// Non-blank lines of `text`, each with its original bytes (indentation, trailing spaces and
/// tabs kept; only the line terminator is dropped), so copying a line gives back what was saved.
fn diagnostic_lines_from_text(text: &str, max_lines: usize) -> Vec<String> {
    let lines: Vec<String> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect();
    if lines.len() <= max_lines {
        return lines;
    }
    if let Some(err_idx) = lines
        .iter()
        .position(|line| line.trim_start().to_ascii_lowercase().starts_with("error"))
    {
        let end = (err_idx + max_lines).min(lines.len());
        return lines[err_idx..end].to_vec();
    }
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].to_vec()
}

fn waiting_step_question(run: &Run, extra_question: Option<&str>) -> Option<String> {
    if let Some(q) = extra_question.map(str::trim).filter(|q| !q.is_empty()) {
        return Some(q.to_string());
    }
    if let Some(node) = run.summary.waiting_on.as_deref()
        && let Some(step) = run.steps.iter().rev().find(|s| s.node_id == node)
    {
        for key in ["question", "prompt", "summary", "message"] {
            if let Some(s) = step
                .output
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(s.to_string());
            }
        }
        if let Some(s) = step
            .output
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(s.to_string());
        }
    }
    run.summary
        .status_detail
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn completed_result_lines(run: &Run) -> Vec<String> {
    for step in run.steps.iter().rev() {
        let lines = result_value_lines(&step.output);
        if !lines.is_empty() {
            return lines;
        }
        if let Some(raw) = step.raw_text.as_deref() {
            let lines = result_text_lines(raw, MAX_RESULT_FIELD_LINES);
            if !lines.is_empty() {
                return lines;
            }
        }
    }
    Vec::new()
}

const MAX_RESULT_LINES: usize = 24;
const MAX_RESULT_FIELD_LINES: usize = 8;

/// Byte offsets where an inline numbered list ("1. a 2. b", "1) a 2) b", "(1) a (2) b") starts each item.
/// Only a run counting up from 1 with at least two items is a list, so versions and decimals stay in place.
fn inline_item_starts(line: &str) -> Vec<usize> {
    let find = |number: usize, from: usize| -> Option<usize> {
        let markers = [format!("({number}) "), format!("{number}. "), format!("{number}) ")];
        markers
            .iter()
            .flat_map(|marker| {
                line[from..]
                    .match_indices(marker.as_str())
                    .map(move |(at, _)| from + at)
            })
            .filter(|at| line[..*at].chars().next_back().is_none_or(char::is_whitespace))
            .min()
    };
    let mut starts = Vec::new();
    let mut from = 0;
    while let Some(at) = find(starts.len() + 1, from) {
        starts.push(at);
        from = at + 1;
    }
    if starts.len() < 2 {
        starts.clear();
    }
    starts
}

/// The non-blank lines of `text`, with each item of an inline numbered list on its own line.
fn result_text_lines(text: &str, max_lines: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in non_empty_trimmed_lines(text, max_lines) {
        let mut from = 0;
        for at in inline_item_starts(&line).into_iter().chain([line.len()]) {
            let piece = line[from..at].trim_end();
            if !piece.trim().is_empty() {
                out.push(piece.to_string());
            }
            from = at;
        }
    }
    out.truncate(max_lines);
    out
}

fn result_field_lines(value: &serde_json::Value) -> Vec<String> {
    match value {
        serde_json::Value::String(s) => result_text_lines(s, MAX_RESULT_FIELD_LINES),
        serde_json::Value::Bool(b) => vec![b.to_string()],
        serde_json::Value::Number(n) => vec![n.to_string()],
        serde_json::Value::Array(items) => {
            let items: Vec<String> = items
                .iter()
                .filter_map(|item| match item {
                    serde_json::Value::String(s) => {
                        let text = s.split_whitespace().collect::<Vec<_>>().join(" ");
                        (!text.is_empty()).then_some(text)
                    }
                    serde_json::Value::Bool(b) => Some(b.to_string()),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                })
                .take(MAX_RESULT_FIELD_LINES)
                .collect();
            if items.len() < 2 {
                items
            } else {
                items.into_iter().map(|item| format!("• {item}")).collect()
            }
        }
        _ => Vec::new(),
    }
}

/// A step's output as preview lines: the headline text first, then each further field as `key: value`, or as its
/// own blank-separated section when it has several lines or items.
fn result_value_lines(value: &serde_json::Value) -> Vec<String> {
    let serde_json::Value::Object(map) = value else {
        return result_field_lines(value);
    };
    let headline = ["summary", "result", "message", "text", "answer", "output"]
        .into_iter()
        .find_map(|key| {
            let lines = result_text_lines(map.get(key)?.as_str()?, MAX_RESULT_FIELD_LINES);
            (!lines.is_empty()).then_some((key, lines))
        });
    let (headline_key, mut out) = match headline {
        Some((key, lines)) => (Some(key), lines),
        None => (None, Vec::new()),
    };
    let mut keys: Vec<&String> = map
        .keys()
        .filter(|key| match headline_key {
            Some(_) => matches!(key.as_str(), "controls" | "issues" | "evidence"),
            None => true,
        })
        .collect();
    keys.sort();
    let mut after_section = out.len() > 1;
    for key in keys {
        let lines = result_field_lines(&map[key]);
        let section = lines.len() > 1;
        if lines.is_empty() {
            continue;
        }
        if !out.is_empty() && (section || after_section) {
            out.push(String::new());
        }
        if section {
            out.push(format!("{key}:"));
            out.extend(lines.into_iter().map(|line| format!("  {line}")));
        } else {
            out.push(format!("{key}: {}", lines[0]));
        }
        after_section = section;
    }
    if out.len() > MAX_RESULT_LINES {
        out.truncate(MAX_RESULT_LINES - 1);
        out.push("…".to_string());
    }
    out
}

fn extract_plain_value_lines(value: &serde_json::Value, max_lines: usize) -> Vec<String> {
    match value {
        serde_json::Value::Null => Vec::new(),
        serde_json::Value::String(s) => non_empty_trimmed_lines(s, max_lines),
        serde_json::Value::Bool(b) => vec![b.to_string()],
        serde_json::Value::Number(n) => vec![n.to_string()],
        serde_json::Value::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                if out.len() >= max_lines {
                    break;
                }
                match item {
                    serde_json::Value::String(s) if !s.trim().is_empty() => {
                        out.push(s.trim().to_string());
                    }
                    serde_json::Value::Bool(b) => out.push(b.to_string()),
                    serde_json::Value::Number(n) => out.push(n.to_string()),
                    _ => {}
                }
            }
            out
        }
        serde_json::Value::Object(map) => {
            for key in ["summary", "result", "message", "text", "answer", "output"] {
                if let Some(serde_json::Value::String(s)) = map.get(key) {
                    let lines = non_empty_trimmed_lines(s, max_lines);
                    if !lines.is_empty() {
                        return lines;
                    }
                }
            }
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = Vec::new();
            for key in keys {
                if out.len() >= max_lines {
                    break;
                }
                let formatted = match &map[key] {
                    serde_json::Value::String(s) if !s.trim().is_empty() => {
                        let first = s
                            .lines()
                            .find(|line| !line.trim().is_empty())
                            .unwrap_or("")
                            .trim();
                        Some(format!("{key}: {first}"))
                    }
                    serde_json::Value::Bool(b) => Some(format!("{key}: {b}")),
                    serde_json::Value::Number(n) => Some(format!("{key}: {n}")),
                    _ => None,
                };
                if let Some(line) = formatted {
                    out.push(line);
                }
            }
            out
        }
    }
}

fn non_empty_trimmed_lines(text: &str, max_lines: usize) -> Vec<String> {
    text.lines()
        .map(|line| line.trim_end_matches('\r').trim_end().to_string())
        .filter(|line| !line.trim().is_empty())
        .take(max_lines)
        .collect()
}

fn step_result_label(outcome: bundle::Outcome) -> String {
    let glyph = bundle::NodeState::Done(outcome).glyph();
    match outcome {
        bundle::Outcome::Ok => glyph.to_string(),
        bundle::Outcome::Failed => format!("{glyph} failed"),
        bundle::Outcome::TimedOut => format!("{glyph} timed_out"),
        bundle::Outcome::Cancelled => format!("{glyph} cancelled"),
        bundle::Outcome::Unknown => format!("{glyph} unknown"),
    }
}

fn pad_table_cell(text: &str, width: usize) -> String {
    let pad = width.saturating_sub(text.width());
    if pad == 0 {
        text.to_string()
    } else {
        format!("{text}{}", " ".repeat(pad))
    }
}

fn format_step_table_row(
    num: &str,
    step: &str,
    result: &str,
    duration: &str,
    agent: Option<&str>,
    widths: (usize, usize, usize, usize),
) -> String {
    let (num_w, step_w, result_w, duration_w) = widths;
    let mut row = format!(
        "{}  {}  {}  {}",
        pad_table_cell(num, num_w),
        pad_table_cell(step, step_w),
        pad_table_cell(result, result_w),
        pad_table_cell(duration, duration_w),
    );
    if let Some(agent_name) = agent.filter(|s| !s.is_empty()) {
        row.push_str("  ");
        row.push_str(agent_name);
    }
    row.trim_end().to_string()
}

fn build_executed_step_table_lines(run: &Run) -> Vec<PreviewLine> {
    if run.steps.is_empty() {
        return Vec::new();
    }
    let has_agent = run.steps.iter().any(|step| step.agent_name.is_some());
    let rows: Vec<(String, &str, String, String, Option<&str>)> = run
        .steps
        .iter()
        .enumerate()
        .map(|(idx, step)| {
            let num = (idx + 1).to_string();
            let outcome = crate::acpx::step_digest::effective_outcome(step);
            let result = step_result_label(outcome);
            let duration = bundle::fmt_duration(step.duration_ms());
            let agent = step.agent_name.as_deref();
            (num, step.node_id.as_str(), result, duration, agent)
        })
        .collect();

    let num_w = rows
        .iter()
        .map(|(num, ..)| num.width())
        .fold("#".width(), usize::max);
    let step_w = rows
        .iter()
        .map(|(_, step, ..)| step.width())
        .fold("step".width(), usize::max);
    let result_w = rows
        .iter()
        .map(|(_, _, result, ..)| result.width())
        .fold("result".width(), usize::max);
    let duration_w = rows
        .iter()
        .map(|(_, _, _, duration, _)| duration.width())
        .fold("duration".width(), usize::max);
    let widths = (num_w, step_w, result_w, duration_w);

    let mut lines = Vec::with_capacity(rows.len() + 1);
    let header = format_step_table_row(
        "#",
        "step",
        "result",
        "duration",
        has_agent.then_some("agent"),
        widths,
    );
    lines.push(PreviewLine::new(PreviewLineKind::Muted, header));

    for (num, step, result, duration, agent) in rows {
        let row_text = format_step_table_row(
            &num,
            step,
            &result,
            &duration,
            if has_agent { agent } else { None },
            widths,
        );
        lines.push(PreviewLine::new(PreviewLineKind::Body, row_text));
    }
    lines
}

// One table per screen. Each ends with the menu, the keys and Esc; rows that depend on the
// run are added before those three by `help_keys`.
const RUNS_KEYS: &[(&str, &str)] = &[
    ("j / k / ↑ / ↓", "Move through the runs"),
    ("PgUp / PgDn", "Move by half a screen"),
    ("Home / End / G", "First / last run"),
    ("Enter", "Open the run"),
    ("s / Tab", "Show the sessions"),
    ("c", "Filters and theme"),
    ("/", "Search the list"),
    ("x", "Hide this run; restore it among the hidden"),
    ("y", "Copy the command that opens the run"),
    ("r", "Read the runs again"),
    ("g", "Menu of the actions here"),
    ("?", "These keys"),
    ("Esc", "Clear the search, or go back"),
];

const SESSIONS_KEYS: &[(&str, &str)] = &[
    ("j / k / ↑ / ↓", "Move through the sessions"),
    ("PgUp / PgDn", "Move by half a screen"),
    ("Home / End / G", "First / last session"),
    ("Enter", "Replay the session"),
    ("a / Tab", "Show all runs"),
    ("c", "Filters and theme"),
    ("/", "Search the list"),
    ("y", "Copy the session id"),
    ("r", "Read the sessions again"),
    ("g", "Menu of the actions here"),
    ("?", "These keys"),
    ("Esc", "Clear the search, or go back"),
];

const GRAPH_KEYS: &[(&str, &str)] = &[
    ("↑ / ↓, k / j", "Select the stage above or below"),
    ("← / →, h / l", "Select a stage beside the current one"),
    ("PgUp / PgDn", "Select a stage one page away"),
    ("Enter", "Open the stage's details, agents or live transcript"),
    ("M", "Live text, full screen"),
    ("r", "Replay the stage's conversation"),
    ("y", "Copy the stage's output"),
    ("g", "Menu of the actions here"),
    ("?", "These keys"),
    ("m / z, Esc", "Return to the stage list"),
];

const RUN_KEYS: &[(&str, &str)] = &[
    ("j / k / ↑ / ↓", "Move through the steps"),
    ("[ / ]", "Previous / next step"),
    ("Enter", "Open the step; its agents, or its live transcript while it runs"),
    ("Space, h / l", "Fold or unfold a step"),
    ("E", "Fold every step"),
    (". / !", "Go to the current step / the next failed one"),
    ("Tab", "Step text: move by line and copy"),
    ("J / K, D / U", "Scroll the step text by rows / by a page"),
    ("z (m)", "Graph, full screen"),
    ("m", "On a running agent step: send it a message"),
    ("M / Z", "Step text, full screen"),
    ("n", "Show or hide heartbeat events"),
    ("r", "Replay the step's conversation; live while it runs"),
    ("y", "Copy the step's output"),
    ("c", "Panels and theme"),
    ("g", "Menu of the actions here"),
    ("?", "These keys"),
    ("Esc", "Back"),
];

const DETAIL_KEYS: &[(&str, &str)] = &[
    ("j / k / ↑ / ↓", "Move by a line"),
    ("PgUp / PgDn", "Move by a page"),
    ("gg / G", "Top / end; at the end it follows live text"),
    ("Enter", "On an agent: open its transcript, live while it runs"),
    ("Click", "Pick an agent; click it again to open it"),
    ("Enter / Space", "Expand or fold a tool call"),
    ("v", "Start or end a range of lines"),
    ("y", "Copy the line or the range"),
    ("Y", "Copy all of it"),
    ("?", "These keys"),
    ("Esc", "End the range, or back to the steps"),
];

const STEP_KEYS: &[(&str, &str)] = &[
    ("Tab / Shift+Tab", "Next / previous tab"),
    ("← / →, [ / ]", "Previous / next step of the run"),
    ("j / k / ↑ / ↓", "Move by a line"),
    ("PgUp / PgDn", "Move by half a screen"),
    ("Home / End / G", "Top / bottom"),
    ("h / l", "Scroll sideways when lines are not wrapped"),
    ("w", "Wrap long lines, or not"),
    ("v", "Start or end a range of lines"),
    ("y", "Copy the line or the range"),
    ("Y", "Copy the whole tab"),
    ("g", "Menu of the actions here"),
    ("?", "These keys"),
    ("Esc", "End the range, or back to the run"),
];

impl AcpxModalState {
    /// The name of the screen that is showing and its keys, and no other screen's.
    fn help_keys(&self) -> (&'static str, Vec<(&'static str, &'static str)>) {
        // Rows that depend on the run go before the closing menu, keys and Esc rows.
        fn add(keys: &mut Vec<(&'static str, &'static str)>, row: (&'static str, &'static str)) {
            let at = keys.len().saturating_sub(3);
            keys.insert(at, row);
        }
        match self.mode {
            Mode::Ledger if self.ledger.tab() == LedgerTab::Sessions => {
                ("Sessions", SESSIONS_KEYS.to_vec())
            }
            Mode::Ledger => ("All runs", RUNS_KEYS.to_vec()),
            Mode::Run => {
                let rv = self.run_view.as_ref();
                if rv.is_some_and(|rv| rv.graph_zoomed()) {
                    return ("Graph", GRAPH_KEYS.to_vec());
                }
                if self.detail.is_focused() {
                    return ("Step text", DETAIL_KEYS.to_vec());
                }
                let mut keys = RUN_KEYS.to_vec();
                if rv.is_some_and(|rv| rv.gate_takes_digits()) {
                    add(&mut keys, ("1-9", "Answer the question with that choice"));
                } else {
                    add(&mut keys, ("1-4", "Turn a panel on or off"));
                    add(&mut keys, ("v", "Turn the graph on or off"));
                }
                if rv.is_some_and(|rv| rv.run().summary.status == bundle::RunStatus::Waiting) {
                    add(&mut keys, ("F5", "Go to the question"));
                }
                if self.open_run_decision_gate().is_some() {
                    add(&mut keys, ("d", "Read the question in full and reply"));
                }
                if self.in_hub {
                    add(&mut keys, ("a", "Ask an agent about this run"));
                }
                ("Run", keys)
            }
            Mode::Step => {
                let mut keys = STEP_KEYS.to_vec();
                // The number keys go as far as this step has tabs.
                let tabs = self.inspector.as_ref().map_or(0, |(_, ins)| ins.tab_count());
                let range = match tabs {
                    0 | 1 => None,
                    2 => Some("1-2"),
                    3 => Some("1-3"),
                    4 => Some("1-4"),
                    5 => Some("1-5"),
                    6 => Some("1-6"),
                    _ => Some("1-7"),
                };
                if let Some(range) = range {
                    keys.insert(1, (range, "Go to a tab by its number"));
                }
                let replays = self
                    .inspector
                    .as_ref()
                    .zip(self.run_view.as_ref())
                    .and_then(|((idx, _), rv)| rv.run().steps.get(*idx))
                    .is_some_and(|step| step.conversation.is_some());
                if replays {
                    add(&mut keys, ("r", "Replay the step's conversation"));
                }
                ("Step", keys)
            }
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::fs;
    use tempfile::TempDir;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    struct TestFixture {
        _tmp: TempDir,
        runs_base: PathBuf,
        sessions_base: PathBuf,
        run_dir: PathBuf,
        events_path: PathBuf,
        session_stream_path: PathBuf,
    }

    #[test]
    fn hide_finished_run_persists_and_restores_without_touching_run() {
        let fx = write_fixture("completed");
        let open = || AcpxModalState::open_with_hidden_runs(
            Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()),
            Some(fx._tmp.path().join("hidden")),
        );
        let manifest = fx.run_dir.join("manifest.json");
        let original = fs::read(&manifest).unwrap();
        let mut modal = open();
        assert_eq!(modal.ledger.lines_run().unwrap().run_id, "run-001");
        assert_eq!(modal.handle_key(&key(KeyCode::Char('x'))), AcpxOutcome::Changed);
        assert!(modal.ledger.lines_run().is_none());

        let mut modal = open();
        assert!(modal.ledger.lines_run().is_none());
        assert!(modal.open_run(&fx.run_dir), "direct open bypasses hiding");
        modal.handle_key(&key(KeyCode::Esc));
        // Hidden runs is the fifth row of the filters popup, after Theme, Search, Only active
        // and Order.
        modal.handle_key(&key(KeyCode::Char('c')));
        for _ in 0..4 {
            modal.handle_key(&key(KeyCode::Down));
        }
        modal.handle_key(&key(KeyCode::Char(' ')));
        modal.handle_key(&key(KeyCode::Esc));
        assert_eq!(modal.ledger.lines_run().unwrap().run_id, "run-001");
        modal.handle_key(&key(KeyCode::Char('x')));
        assert!(modal.ledger.lines_run().is_none());
        assert_eq!(open().ledger.lines_run().unwrap().run_id, "run-001");
        assert_eq!(fs::read(manifest).unwrap(), original);
    }

    #[test]
    fn waiting_run_cannot_be_hidden() {
        let fx = write_fixture("waiting");
        let mut modal = AcpxModalState::open_with_hidden_runs(
            Some(fx.runs_base), Some(fx.sessions_base),
            Some(fx._tmp.path().join("hidden")),
        );
        modal.handle_key(&key(KeyCode::Char('x')));
        assert_eq!(modal.ledger.lines_run().unwrap().run_id, "run-001");
        assert!(!modal.hidden_runs_dir.as_ref().unwrap().exists());
    }

    fn write_fixture(status: &str) -> TestFixture {
        let tmp = tempfile::tempdir().expect("tempdir");
        let runs_base = tmp.path().join("runs");
        let sessions_base = tmp.path().join("sessions");
        let run_dir = runs_base.join("run-001");
        let proj_dir = run_dir.join("projections");
        fs::create_dir_all(&proj_dir).expect("create projections dir");
        fs::create_dir_all(&sessions_base).expect("create sessions dir");

        let events_path = run_dir.join("sess-1.events.ndjson");
        fs::write(&events_path, "{}\n").expect("write events");

        let live_json = format!(
            r#"{{
                "runId": "run-001",
                "flowName": "deploy-flow",
                "runTitle": "Deploy Production",
                "status": "{status}",
                "startedAt": "2025-03-01T10:00:00Z",
                "updatedAt": "2025-03-01T10:01:00Z",
                "currentNode": "verify"
            }}"#
        );
        fs::write(proj_dir.join("live.json"), live_json).expect("write live.json");

        let flow_json = r#"{
            "name": "deploy-flow",
            "startAt": "plan",
            "nodes": {
                "plan": { "nodeType": "acp", "summary": "Draft deployment plan" },
                "verify": { "nodeType": "action", "summary": "Run verification suite", "actionExecution": "shell" }
            },
            "edges": [
                { "from": "plan", "to": "verify" }
            ]
        }"#;
        fs::write(run_dir.join("flow.json"), flow_json).expect("write flow.json");

        let steps_json = r#"[
            {
                "attemptId": "plan#1",
                "nodeId": "plan",
                "nodeType": "acp",
                "outcome": "ok",
                "startedAt": "2025-03-01T10:00:00Z",
                "finishedAt": "2025-03-01T10:00:30Z",
                "promptText": "Create plan",
                "output": "Plan ready",
                "agent": { "agentName": "claude" },
                "trace": {
                    "conversation": {
                        "sessionId": "sess-1",
                        "eventStartSeq": 1,
                        "eventEndSeq": 12
                    }
                }
            },
            {
                "attemptId": "verify#1",
                "nodeId": "verify",
                "nodeType": "action",
                "outcome": "ok",
                "startedAt": "2025-03-01T10:00:31Z",
                "finishedAt": "2025-03-01T10:00:55Z",
                "output": { "passed": true },
                "trace": {
                    "action": {
                        "actionType": "shell",
                        "command": "cargo",
                        "args": ["test"],
                        "exitCode": 0,
                        "durationMs": 2400
                    }
                }
            }
        ]"#;
        fs::write(proj_dir.join("steps.json"), steps_json).expect("write steps.json");

        let trace_ndjson = r#"{"seq":1,"at":"2025-03-01T10:00:00Z","scope":"node","type":"node_started","nodeId":"plan","attemptId":"plan#1"}
{"seq":2,"at":"2025-03-01T10:00:31Z","scope":"node","type":"node_started","nodeId":"verify","attemptId":"verify#1"}
"#;
        fs::write(run_dir.join("trace.ndjson"), trace_ndjson).expect("write trace.ndjson");

        let manifest_json = format!(
            r#"{{
                "runId": "run-001",
                "flowName": "deploy-flow",
                "startedAt": "2025-03-01T10:00:00Z",
                "sessions": [
                    {{
                        "id": "sess-1",
                        "handle": "main",
                        "eventsPath": "{}",
                        "agentName": "claude"
                    }}
                ]
            }}"#,
            events_path.display()
        );
        fs::write(run_dir.join("manifest.json"), manifest_json).expect("write manifest.json");

        let session_stream_path = sessions_base.join("rec-100.stream.ndjson");
        fs::write(&session_stream_path, "{}\n").expect("write session stream");
        let session_json = r#"{
            "acpx_record_id": "rec-100",
            "acp_session_id": "acp-sess-100",
            "name": "triage",
            "title": "Bug Triage Session",
            "agent_command": "claude-code",
            "cwd": "/tmp/project",
            "created_at": "2025-03-01T09:00:00Z",
            "last_used_at": "2025-03-01T09:30:00Z",
            "closed": false,
            "messages": [
                { "role": "user" },
                { "role": "assistant" }
            ],
            "cumulative_token_usage": { "total_tokens": 1500 }
        }"#;
        fs::write(sessions_base.join("rec-100.json"), session_json).expect("write session record");

        TestFixture {
            _tmp: tmp,
            runs_base,
            sessions_base,
            run_dir,
            events_path,
            session_stream_path,
        }
    }

    fn buffer_text(buf: &Buffer) -> String {
        let area = buf.area;
        let mut out = String::new();
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    /// The whole modal as text, one line per screen row.
    fn drawn_modal(state: &mut AcpxModalState, width: u16, height: u16) -> String {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        render_acpx_modal(&mut buf, area, state, false);
        (0..height)
            .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn all_runs_is_one_line_per_run_wide_and_narrow() {
        let fx = write_fixture("completed");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        for (width, height) in [(160, 30), (70, 16)] {
            let drawn = drawn_modal(&mut state, width, height);
            assert_eq!(
                drawn.matches("Deploy Production").count(),
                1,
                "the run is drawn once at {width}x{height}:\n{drawn}"
            );
            assert!(drawn.contains("deploy-flow"), "{drawn}");
            assert!(drawn.contains("1 run"), "{drawn}");
            // The footer is the window's; the list draws none of its own.
            assert!(drawn.matches("Esc back").count() <= 1, "{drawn}");
            // No filter is on the screen until the popup is asked for.
            assert!(!drawn.contains("Only active"), "{drawn}");
        }
        assert_eq!(
            state.active_shortcut_labels(),
            vec!["\u{21B5} open", "s sessions", "c filters, theme", "/ search", "Esc back", "g menu"]
        );
    }

    #[test]
    fn all_runs_says_passed_as_home_does() {
        let fx = write_fixture("completed");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        let drawn = drawn_modal(&mut state, 120, 24);
        assert!(drawn.contains("passed"), "{drawn}");
        assert!(!drawn.contains("completed"), "{drawn}");
    }

    #[test]
    fn step_help_counts_the_tabs_the_step_has() {
        let fx = write_fixture("completed");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        state.handle_key(&key(KeyCode::Enter));
        assert!(state.open_step_at(0));
        let tabs = state.inspector.as_ref().map_or(0, |(_, ins)| ins.tab_count());
        assert!((3..=7).contains(&tabs), "{tabs} tabs");
        let range = format!("1-{tabs}");
        let (_, keys) = state.help_keys();
        let numbered: Vec<_> =
            keys.iter().filter(|(_, what)| what.contains("tab by its number")).collect();
        assert_eq!(numbered.len(), 1, "{keys:?}");
        assert_eq!(numbered[0].0, range, "{keys:?}");
        state.handle_key(&key(KeyCode::Char('?')));
        let drawn = drawn_modal(&mut state, 120, 34);
        assert!(drawn.contains(&range), "{drawn}");
        assert!(tabs == 7 || !drawn.contains("1-7"), "{drawn}");
    }

    #[test]
    fn the_lists_filters_are_in_the_c_popup() {
        let fx = write_fixture("completed");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        state.handle_key(&key(KeyCode::Char('c')));
        assert_eq!(state.active_shortcut_labels(), vec!["Space change", "Esc close"]);
        let drawn = drawn_modal(&mut state, 100, 24);
        for row in ["Filters", "Theme", "Search", "Only active", "Order", "Hidden runs"] {
            assert!(drawn.contains(row), "the popup lists {row}:\n{drawn}");
        }
        // Only active: the finished run leaves the list, and the popup stays open.
        state.handle_key(&key(KeyCode::Down));
        state.handle_key(&key(KeyCode::Down));
        state.handle_key(&key(KeyCode::Char(' ')));
        assert!(state.ledger.lines_popup_open());
        assert!(state.ledger.lines_run().is_none());
        // While it is open, `?` and `g` are not the list's.
        state.handle_key(&key(KeyCode::Char('?')));
        assert!(!state.help_open);
        state.handle_key(&key(KeyCode::Esc));
        assert!(!state.ledger.lines_popup_open());
        let drawn = drawn_modal(&mut state, 100, 24);
        assert!(drawn.contains("0 of 1 run"), "{drawn}");
        assert!(drawn.contains("active only"), "{drawn}");
        assert!(drawn.contains("No runs match the filters"), "{drawn}");
    }

    #[test]
    fn sessions_has_the_look_and_the_keys_of_all_runs() {
        let fx = write_fixture("completed");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        state.handle_key(&key(KeyCode::Char('s')));
        assert!(state.showing_sessions());
        assert_eq!(
            state.active_shortcut_labels(),
            vec!["\u{21B5} open", "a all runs", "c filters, theme", "/ search", "Esc back", "g menu"]
        );
        let drawn = drawn_modal(&mut state, 120, 24);
        assert_eq!(drawn.matches("Bug Triage Session").count(), 1, "{drawn}");
        // The acpx record, and the session the run's agent step ran in.
        assert!(drawn.contains("2 sessions"), "{drawn}");
        assert_eq!(drawn.matches("Deploy Production \u{00B7} plan").count(), 1, "{drawn}");
        // The same popup, without the row that is only about runs.
        state.handle_key(&key(KeyCode::Char('c')));
        let drawn = drawn_modal(&mut state, 120, 24);
        assert!(drawn.contains("Only active") && !drawn.contains("Hidden runs"), "{drawn}");
        state.handle_key(&key(KeyCode::Esc));
        state.handle_key(&key(KeyCode::Char('a')));
        assert!(!state.showing_sessions());
        // Tab goes between the two as well.
        state.handle_key(&key(KeyCode::Tab));
        assert!(state.showing_sessions());
    }

    /// A live workflow server run whose scout ran on sonnet and build on fable, with review
    /// running on opus. Returns the run folder.
    fn write_three_model_run(mirror: &Path) -> PathBuf {
        let run_dir = mirror.join("hub-run-7");
        fs::create_dir_all(run_dir.join("projections")).unwrap();
        for session in ["scout", "build", "review"] {
            let dir = run_dir.join("sessions").join(session);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("events.ndjson"), "{}\n").unwrap();
        }
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let live = serde_json::json!({
            "runId": "hub-run-7",
            "flowName": "hub-tui",
            "runTitle": "Hub Build",
            "status": "running",
            "startedAt": now,
            "updatedAt": now,
            "currentNode": "review"
        });
        fs::write(run_dir.join("projections").join("live.json"), live.to_string()).unwrap();
        let manifest =
            serde_json::json!({ "runId": "hub-run-7", "flowName": "hub-tui", "startedAt": now });
        fs::write(run_dir.join("manifest.json"), manifest.to_string()).unwrap();
        let node = |model: &str, handle: &str| {
            serde_json::json!({
                "nodeType": "acp",
                "profile": "claude",
                "modelId": model,
                "session": { "handle": handle }
            })
        };
        let flow = serde_json::json!({
            "name": "hub-tui",
            "startAt": "scout",
            "nodes": {
                "scout": node("sonnet", "scout"),
                "build": node("fable", "build"),
                "review": node("opus", "review")
            },
            "edges": [
                { "from": "scout", "to": "build" },
                { "from": "build", "to": "review" }
            ]
        });
        fs::write(run_dir.join("flow.json"), flow.to_string()).unwrap();
        let step = |name: &str, model: &str| {
            serde_json::json!({
                "attemptId": format!("{name}#1"),
                "nodeId": name,
                "nodeType": "acp",
                "outcome": "ok",
                "startedAt": now,
                "finishedAt": now,
                "promptText": "Do it",
                "output": "Done",
                "session": {
                    "agentName": "claude",
                    "handle": name,
                    "requestedSettings": { "model": model }
                }
            })
        };
        let steps = serde_json::json!([step("scout", "sonnet"), step("build", "fable")]);
        fs::write(run_dir.join("projections").join("steps.json"), steps.to_string()).unwrap();
        run_dir
    }

    #[test]
    fn each_agent_session_of_a_run_is_a_row_with_its_model_and_only_the_running_one_is_live() {
        let fx = write_fixture("completed");
        let mirror = fx.runs_base.parent().unwrap().join("mirror");
        let run_dir = write_three_model_run(&mirror);
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        state.set_runs_mirror(Some(mirror));
        state.handle_key(&key(KeyCode::Char('s')));

        let drawn = drawn_modal(&mut state, 120, 24);
        // Three for the hub run, one for the acpx run's agent step, and the acpx record.
        assert!(drawn.contains("5 sessions"), "{drawn}");
        assert_eq!(drawn.matches("Hub Build").count(), 3, "{drawn}");
        assert!(drawn.contains("MODEL"), "{drawn}");
        for (step, model) in [("scout", "sonnet"), ("build", "fable"), ("review", "opus")] {
            let title = format!("Hub Build \u{00B7} {step}");
            let row = drawn
                .lines()
                .find(|line| line.contains(&title))
                .unwrap_or_else(|| panic!("no row for {step}:\n{drawn}"));
            assert!(row.contains(model), "{step} ran on {model}: {row}");
            assert!(row.contains("claude"), "{row}");
        }
        // Only the step that is running is live, and it says its own model.
        assert_eq!(drawn.matches('\u{25CF}').count(), 1, "{drawn}");
        let live = drawn.lines().find(|line| line.contains('\u{25CF}')).unwrap();
        assert!(
            live.contains("review") && live.contains("opus") && live.contains("live"),
            "{live}"
        );

        // Too narrow for a model column: the model stays, beside the agent.
        let drawn = drawn_modal(&mut state, 70, 16);
        assert!(!drawn.contains("MODEL"), "{drawn}");
        for who in ["claude \u{00B7} sonnet", "claude \u{00B7} fable", "claude \u{00B7} opus"] {
            assert!(drawn.contains(who), "{who} at 70 columns:\n{drawn}");
        }
        assert_eq!(drawn.matches('\u{25CF}').count(), 1, "{drawn}");

        // Only active leaves the running step's session, and Enter replays its own log.
        state.handle_key(&key(KeyCode::Char('c')));
        state.handle_key(&key(KeyCode::Down));
        state.handle_key(&key(KeyCode::Down));
        state.handle_key(&key(KeyCode::Char(' ')));
        state.handle_key(&key(KeyCode::Esc));
        let drawn = drawn_modal(&mut state, 120, 24);
        assert!(drawn.contains("1 of 5 sessions"), "{drawn}");
        match state.handle_key(&key(KeyCode::Enter)) {
            AcpxOutcome::Replay(request) => {
                assert_eq!(
                    request.events_path,
                    run_dir.join("sessions").join("review").join("events.ndjson")
                );
                assert_eq!(request.session_id, "review");
            }
            _ => panic!("Enter on a session replays it"),
        }
    }

    #[test]
    fn an_old_session_has_an_age_and_no_live_dot() {
        let fx = write_fixture("completed");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        state.handle_key(&key(KeyCode::Char('s')));
        for (width, height) in [(120, 24), (70, 16)] {
            let drawn = drawn_modal(&mut state, width, height);
            assert_eq!(drawn.matches("Bug Triage Session").count(), 1, "{drawn}");
            assert!(drawn.contains("AGE"), "an age column at {width}:\n{drawn}");
            assert!(drawn.contains("idle"), "{drawn}");
            // The record says it is not closed, but nothing has used it since 2025.
            assert!(drawn.contains('\u{25CB}') && !drawn.contains('\u{25CF}'), "{drawn}");
        }
    }

    #[test]
    fn a_running_workflow_runs_session_is_listed_and_is_the_live_one() {
        let fx = write_fixture("completed");
        let mirror = fx.runs_base.parent().unwrap().join("mirror");
        let run_dir = mirror.join("hub-run-9");
        let events = run_dir.join("sessions").join("main").join("events.ndjson");
        fs::create_dir_all(events.parent().unwrap()).unwrap();
        fs::create_dir_all(run_dir.join("projections")).unwrap();
        fs::write(&events, "{}\n").unwrap();
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        fs::write(
            run_dir.join("projections").join("live.json"),
            format!(
                r#"{{"runId":"hub-run-9","flowName":"hub-tui","runTitle":"Hub Build","status":"running","startedAt":"{now}","updatedAt":"{now}"}}"#
            ),
        )
        .unwrap();
        fs::write(
            run_dir.join("manifest.json"),
            format!(r#"{{"runId":"hub-run-9","flowName":"hub-tui","startedAt":"{now}"}}"#),
        )
        .unwrap();

        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        state.set_runs_mirror(Some(mirror));
        state.handle_key(&key(KeyCode::Char('s')));
        let drawn = drawn_modal(&mut state, 100, 20);
        assert!(drawn.contains("3 sessions"), "{drawn}");
        assert_eq!(drawn.matches("Hub Build").count(), 1, "{drawn}");
        assert!(drawn.contains("Bug Triage Session"), "{drawn}");
        // Only the running run's session is alive.
        assert_eq!(drawn.matches('\u{25CF}').count(), 1, "{drawn}");
        assert!(drawn.contains("live"), "{drawn}");

        // Only active, from the popup: the old session leaves the list.
        state.handle_key(&key(KeyCode::Char('c')));
        state.handle_key(&key(KeyCode::Down));
        state.handle_key(&key(KeyCode::Down));
        state.handle_key(&key(KeyCode::Char(' ')));
        state.handle_key(&key(KeyCode::Esc));
        let drawn = drawn_modal(&mut state, 100, 20);
        assert!(drawn.contains("1 of 3 sessions"), "{drawn}");
        assert!(drawn.contains("Hub Build") && !drawn.contains("Bug Triage Session"), "{drawn}");

        // Enter replays it from the run's own event log.
        match state.handle_key(&key(KeyCode::Enter)) {
            AcpxOutcome::Replay(request) => {
                assert_eq!(request.events_path, events);
                assert_eq!(request.session_id, "main");
            }
            _ => panic!("Enter on a session replays it"),
        }
    }

    #[test]
    fn the_graph_is_drawn_when_the_run_screen_opens_and_1_agrees_with_the_popup() {
        let fx = write_fixture("completed");
        let mut state = run_screen_at(&fx.runs_base, &fx.sessions_base);
        // Steps and step text off: the graph, and under it the note that says so.
        state.handle_key(&key(KeyCode::Char('2')));
        state.handle_key(&key(KeyCode::Char('3')));
        let note_row = |drawn: &str| {
            drawn
                .lines()
                .position(|line| line.contains("Steps and step text are off"))
                .unwrap_or_else(|| panic!("no note:\n{drawn}"))
        };

        let open = drawn_modal(&mut state, 80, 30);
        assert_eq!(popup_value(&mut state, "Graph (1)", 80), "on");

        state.handle_key(&key(KeyCode::Char('1')));
        let off = drawn_modal(&mut state, 80, 30);
        assert_eq!(popup_value(&mut state, "Graph (1)", 80), "off");
        assert!(
            note_row(&open) > note_row(&off),
            "at 80 columns the graph is drawn while the popup says on:\n{open}\n{off}"
        );

        state.handle_key(&key(KeyCode::Char('1')));
        let on_again = drawn_modal(&mut state, 80, 30);
        assert_eq!(note_row(&on_again), note_row(&open), "{on_again}");
        assert_eq!(popup_value(&mut state, "Graph (1)", 80), "on");

        // v is the graph's older key and does what 1 does.
        state.handle_key(&key(KeyCode::Char('v')));
        assert_eq!(popup_value(&mut state, "Graph (1)", 80), "off");
        assert_eq!(note_row(&drawn_modal(&mut state, 80, 30)), note_row(&off));
    }

    /// The fixture's run on the run screen, every panel as it starts, nothing remembered.
    fn run_screen_at(runs: &std::path::Path, sessions: &std::path::Path) -> AcpxModalState {
        let mut state =
            AcpxModalState::open_at(Some(runs.to_path_buf()), Some(sessions.to_path_buf()));
        state.handle_key(&key(KeyCode::Enter));
        assert_eq!(state.mode(), Mode::Run);
        state.panels = Panels::new("run", &RUN_PANELS);
        state
    }

    /// What the `c` popup says beside `name`.
    fn popup_value(state: &mut AcpxModalState, name: &str, width: u16) -> String {
        state.handle_key(&key(KeyCode::Char('c')));
        let drawn = drawn_modal(state, width, 30);
        state.handle_key(&key(KeyCode::Esc));
        let row = drawn
            .lines()
            .find(|line| line.contains(name))
            .unwrap_or_else(|| panic!("no {name} row:\n{drawn}"));
        row.split(name)
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap_or("")
            .to_string()
    }

    /// Step rows that start with the selection marker.
    fn selected_step_rows(drawn: &str) -> usize {
        drawn
            .lines()
            .filter(|line| {
                line.trim_start().strip_prefix('\u{25B8}').is_some_and(|rest| {
                    rest.trim_start().starts_with(|c: char| c.is_ascii_digit())
                })
            })
            .count()
    }

    #[test]
    fn steps_and_step_text_each_show_and_leave_at_80_and_120_columns() {
        for width in [80u16, 120] {
            let fx = write_fixture("completed");
            let mut state = run_screen_at(&fx.runs_base, &fx.sessions_base);
            state.handle_key(&key(KeyCode::Char('1')));

            // Both on: the steps, and the step's text beside them or under them.
            let drawn = drawn_modal(&mut state, width, 30);
            let both = state.detail_rect.unwrap_or_else(|| panic!("no step text at {width}:\n{drawn}"));
            assert_eq!(selected_step_rows(&drawn), 1, "{drawn}");

            // Step text off: it leaves the screen and the popup says so.
            state.handle_key(&key(KeyCode::Char('3')));
            let drawn = drawn_modal(&mut state, width, 30);
            assert!(state.detail_rect.is_none(), "{drawn}");
            assert_eq!(selected_step_rows(&drawn), 1, "{drawn}");
            assert_eq!(popup_value(&mut state, "Step text (3)", width), "off");

            // Steps off and step text on: the text takes the whole body.
            state.handle_key(&key(KeyCode::Char('3')));
            state.handle_key(&key(KeyCode::Char('2')));
            let drawn = drawn_modal(&mut state, width, 30);
            let alone = state.detail_rect.unwrap_or_else(|| panic!("no step text at {width}:\n{drawn}"));
            assert_eq!(selected_step_rows(&drawn), 0, "{drawn}");
            assert_eq!(popup_value(&mut state, "Step text (3)", width), "on");
            if width < 110 {
                assert_eq!(both.width, alone.width);
                assert!(both.y > alone.y && both.height < alone.height, "{both:?} {alone:?}");
            } else {
                assert_eq!(both.y, alone.y);
                assert!(both.x > alone.x && both.width < alone.width, "{both:?} {alone:?}");
            }

            // Both off: a line says how to bring them back.
            state.handle_key(&key(KeyCode::Char('3')));
            let drawn = drawn_modal(&mut state, width, 30);
            assert!(state.detail_rect.is_none(), "{drawn}");
            assert!(drawn.contains("Steps and step text are off"), "{drawn}");
        }
    }

    #[test]
    fn only_the_selected_step_row_starts_with_the_marker() {
        let fx = write_fixture("completed");
        let mut state = run_screen_at(&fx.runs_base, &fx.sessions_base);
        state.handle_key(&key(KeyCode::Char('1')));
        state.handle_key(&key(KeyCode::Char('3')));
        let drawn = drawn_modal(&mut state, 120, 30);
        assert_eq!(selected_step_rows(&drawn), 1, "{drawn}");
        assert!(!drawn.lines().any(|line| line.trim_start().starts_with('\u{25BE}')), "{drawn}");
        state.handle_key(&key(KeyCode::Down));
        let drawn = drawn_modal(&mut state, 120, 30);
        assert_eq!(selected_step_rows(&drawn), 1, "{drawn}");
    }

    #[test]
    fn the_text_cursor_never_draws_a_second_marker_on_a_fold_row() {
        let fx = write_fixture("completed");
        let mut state = run_screen_at(&fx.runs_base, &fx.sessions_base);
        drawn_modal(&mut state, 120, 30);
        state.handle_key(&key(KeyCode::Tab));
        assert!(state.detail.is_focused());
        for _ in 0..300 {
            let drawn = drawn_modal(&mut state, 120, 30);
            assert!(!drawn.contains("\u{25B8} \u{25B8}"), "{drawn}");
            assert!(!drawn.contains("\u{25B8} \u{25BE}"), "{drawn}");
            if matches!(state.handle_key(&key(KeyCode::Char('j'))), AcpxOutcome::Unchanged) {
                break;
            }
        }
    }

    #[test]
    fn in_the_full_screen_text_view_gg_and_g_move_and_no_menu_opens() {
        let fx = write_fixture("completed");
        let mut state = run_screen_at(&fx.runs_base, &fx.sessions_base);
        drawn_modal(&mut state, 120, 30);
        state.handle_key(&key(KeyCode::Char('M')));
        drawn_modal(&mut state, 120, 30);
        assert!(state.detail.is_focused());
        let labels = state.active_shortcut_labels();
        assert!(labels.contains(&"gg top") && labels.contains(&"G end, follow"), "{labels:?}");

        state.handle_key(&key(KeyCode::Char('G')));
        // One g waits for the second and is not the menu's g.
        assert!(matches!(state.handle_key(&key(KeyCode::Char('g'))), AcpxOutcome::Unchanged));
        assert!(state.menu.is_none());
        state.handle_key(&key(KeyCode::Char('g')));
        assert!(state.menu.is_none());
        assert!(state.detail.is_focused());
        // The number keys do not switch panels under the text.
        state.handle_key(&key(KeyCode::Char('3')));
        assert_eq!(popup_value_closed(&state), [true; 4]);

        state.handle_key(&key(KeyCode::Esc));
        drawn_modal(&mut state, 120, 30);
        assert!(!state.detail.is_focused());
        assert!(state.active_shortcut_labels().contains(&"c panels, theme"));
    }

    fn popup_value_closed(state: &AcpxModalState) -> [bool; 4] {
        state.run_panels_on()
    }

    #[test]
    fn question_mark_lists_the_keys_of_the_screen_it_was_opened_on() {
        let fx = write_fixture("completed");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        state.handle_key(&key(KeyCode::Char('?')));
        assert_eq!(state.active_shortcut_labels(), vec!["j/k scroll", "Esc close"]);
        let (title, keys) = state.help_keys();
        assert_eq!(title, "All runs");
        assert!(keys.iter().any(|(key, _)| *key == "x"));
        let drawn = drawn_modal(&mut state, 100, 30);
        assert!(drawn.contains("Keys \u{00B7} All runs"), "{drawn}");
        assert!(drawn.contains("Hide this run"), "{drawn}");
        assert!(!drawn.contains("Replay the session"), "{drawn}");
        // An arrow scrolls and keeps it open; any other key closes it.
        state.handle_key(&key(KeyCode::Down));
        assert!(state.help_open);
        state.handle_key(&key(KeyCode::Char('q')));
        assert!(!state.help_open);

        state.handle_key(&key(KeyCode::Char('s')));
        state.handle_key(&key(KeyCode::Char('?')));
        let (title, keys) = state.help_keys();
        assert_eq!(title, "Sessions");
        assert!(!keys.iter().any(|(key, _)| *key == "x"));
        let drawn = drawn_modal(&mut state, 100, 30);
        assert!(drawn.contains("Replay the session"), "{drawn}");
        assert!(!drawn.contains("Hide this run"), "{drawn}");
        state.handle_key(&key(KeyCode::Esc));

        state.handle_key(&key(KeyCode::Char('a')));
        state.handle_key(&key(KeyCode::Enter));
        assert_eq!(state.mode(), Mode::Run);
        assert_eq!(state.help_keys().0, "Run");
        assert!(state.open_step_at(0));
        let (title, keys) = state.help_keys();
        assert_eq!(title, "Step");
        assert!(keys.iter().any(|(key, _)| *key == "w"));
        assert!(!keys.iter().any(|(key, _)| *key == "x"));
    }

    #[test]
    fn a_finished_step_always_has_output_prompt_and_response_tabs() {
        let fx = write_fixture("completed");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        state.handle_key(&key(KeyCode::Enter));
        let steps = state.run_view.as_ref().map_or(0, |rv| rv.run().steps.len());
        assert!(steps > 0);
        for idx in 0..steps {
            assert!(state.open_step_at(idx));
            assert_eq!(state.mode(), Mode::Step);
            let drawn = drawn_modal(&mut state, 120, 30);
            for tab in ["1 Output", "2 Prompt", "3 Response"] {
                assert!(drawn.contains(tab), "step {idx} has the tab {tab}:\n{drawn}");
            }
        }
    }

    #[test]
    fn replay_on_acp_step_returns_expected_request() {
        let fx = write_fixture("completed");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        state.handle_key(&key(KeyCode::Enter));
        assert_eq!(state.mode(), Mode::Run);

        // Select step 0 ("plan", which has conversation sess-1)
        if let Some(rv) = state.run_view.as_mut() {
            rv.select_step(0);
        }

        let out = state.handle_key(&key(KeyCode::Char('r')));
        assert_eq!(
            out,
            AcpxOutcome::Replay(ReplayRequest {
                events_path: fx.events_path,
                range: Some((1, 12)),
                session_id: "sess-1".to_string(),
                title: "Deploy Production › plan".to_string(),
            })
        );
    }

    #[test]
    fn opening_session_in_ledger_returns_replay_with_none_range() {
        let fx = write_fixture("completed");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        // `s` shows the sessions.
        state.handle_key(&key(KeyCode::Char('s')));
        assert_eq!(state.ledger.tab(), self::ledger::LedgerTab::Sessions);

        let out = state.handle_key(&key(KeyCode::Enter));
        assert_eq!(
            out,
            AcpxOutcome::Replay(ReplayRequest {
                events_path: fx.session_stream_path,
                range: None,
                session_id: "acp-sess-100".to_string(),
                title: "acpx · Bug Triage Session".to_string(),
            })
        );
    }

    #[test]
    fn poll_detects_live_json_status_change_on_disk() {
        let fx = write_fixture("running");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        assert!(state.wants_poll());

        // Open the running run
        state.handle_key(&key(KeyCode::Enter));
        assert_eq!(state.mode(), Mode::Run);
        assert!(state.wants_poll());
        assert!(!state.poll());

        // Update live.json on disk to completed
        let updated_live = r#"{
            "runId": "run-001",
            "flowName": "deploy-flow",
            "runTitle": "Deploy Production",
            "status": "completed",
            "startedAt": "2025-03-01T10:00:00Z",
            "updatedAt": "2025-03-01T10:02:00Z",
            "finishedAt": "2025-03-01T10:02:00Z"
        }"#;
        fs::write(
            fx.run_dir.join("projections").join("live.json"),
            updated_live,
        )
        .expect("rewrite live.json");

        assert!(state.poll());
        assert!(!state.wants_poll());
    }

    #[test]
    fn wants_poll_is_false_for_waiting_run() {
        let fx = write_fixture("waiting");
        let mut state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        // The list is always re-read: new runs appear from outside.
        assert!(state.wants_poll());

        state.handle_key(&key(KeyCode::Enter));
        assert_eq!(state.mode(), Mode::Run);
        assert!(!state.wants_poll());
    }

    fn write_custom_run(
        runs_base: &Path,
        run_id: &str,
        live_json: &str,
        flow_json: &str,
        steps_json: &str,
        run_json: Option<&str>,
    ) -> PathBuf {
        let run_dir = runs_base.join(run_id);
        let proj_dir = run_dir.join("projections");
        fs::create_dir_all(&proj_dir).expect("create projections dir");
        fs::write(proj_dir.join("live.json"), live_json).expect("write live.json");
        fs::write(run_dir.join("flow.json"), flow_json).expect("write flow.json");
        fs::write(proj_dir.join("steps.json"), steps_json).expect("write steps.json");
        if let Some(rj) = run_json {
            fs::write(proj_dir.join("run.json"), rj).expect("write run.json");
        }
        run_dir
    }


    /// One run on disk, opened in the ledger with its preview built.
    fn single_run_state(
        status: &str,
        status_detail: Option<&str>,
        steps: serde_json::Value,
    ) -> (tempfile::TempDir, AcpxModalState) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let runs_base = tmp.path().join("runs");
        let sessions_base = tmp.path().join("sessions");
        fs::create_dir_all(&sessions_base).expect("sessions dir");
        let live_json = serde_json::json!({
            "runId": "run-one",
            "flowName": "one-flow",
            "runTitle": "One Flow",
            "status": status,
            "statusDetail": status_detail,
            "startedAt": "2025-03-01T10:00:00Z",
            "updatedAt": "2025-03-01T10:05:00Z",
            "finishedAt": "2025-03-01T10:05:00Z"
        })
        .to_string();
        let flow_json = r#"{
            "name": "one-flow",
            "startAt": "check",
            "nodes": { "check": { "nodeType": "action" } },
            "edges": []
        }"#;
        write_custom_run(
            &runs_base,
            "run-one",
            &live_json,
            flow_json,
            &steps.to_string(),
            None,
        );
        let state = AcpxModalState::open_at(Some(runs_base), Some(sessions_base));
        (tmp, state)
    }

    fn one_step(outcome: &str, error: Option<&str>, output: serde_json::Value) -> serde_json::Value {
        serde_json::json!([{
            "attemptId": "check#1",
            "nodeId": "check",
            "nodeType": "action",
            "outcome": outcome,
            "startedAt": "2025-03-01T10:00:00Z",
            "finishedAt": "2025-03-01T10:05:00Z",
            "error": error,
            "output": output
        }])
    }

    #[test]
    fn diagnostic_lines_keep_original_bytes_except_the_line_terminator() {
        let text = "error[E0308]: mismatched  \t\n  --> src/a.rs:1:1 \r\n\n   \nlast\t\r\n";
        assert_eq!(
            diagnostic_lines_from_text(text, 4),
            vec![
                "error[E0308]: mismatched  \t".to_string(),
                "  --> src/a.rs:1:1 ".to_string(),
                "last\t".to_string(),
            ]
        );
    }




    #[test]
    fn row_extra_reads_gate_answer_and_handles_missing_or_malformed_gate() {
        let fx = write_fixture("completed");
        let run_json_path = fx.run_dir.join("projections").join("run.json");

        fs::write(
            &run_json_path,
            r#"{"input":{"gate":{"runId":"r1","node":"g","choice":"approve"}}}"#,
        )
        .expect("write run.json");
        let runs = bundle::list_runs(&fx.runs_base);
        let summary = runs.first().expect("one run");
        let extra = row_extra(summary);
        assert_eq!(
            extra.answers,
            Some(GateAnswer {
                run_id: "r1".into(),
                choice: "approve".into(),
            })
        );

        fs::write(&run_json_path, r#"{"input":{"other":1}}"#).expect("write run.json without gate");
        let extra = row_extra(summary);
        assert_eq!(extra.answers, None);

        fs::write(&run_json_path, r#"{"input":{"gate":"not-an-object"}}"#)
            .expect("write run.json with string gate");
        let extra = row_extra(summary);
        assert_eq!(extra.answers, None);
    }

    #[test]
    fn run_outside_extras_limit_gets_answers_with_empty_rail() {
        let fx = write_fixture("completed");
        fs::write(
            fx.run_dir.join("projections").join("run.json"),
            r#"{"input":{"gate":{"runId":"waiting-run","node":"g","choice":"ship"}}}"#,
        )
        .expect("write old run.json");

        for i in 0..EXTRAS_LIMIT {
            let dir = fx.runs_base.join(format!("newer-{i:03}"));
            let proj = dir.join("projections");
            fs::create_dir_all(&proj).expect("create newer proj");
            let live = format!(
                r#"{{
                    "runId": "newer-{i:03}",
                    "flowName": "deploy-flow",
                    "runTitle": "Newer {i}",
                    "status": "completed",
                    "startedAt": "2025-03-02T10:{:02}:{:02}Z",
                    "updatedAt": "2025-03-02T10:{:02}:{:02}Z"
                }}"#,
                i / 60,
                i % 60,
                i / 60,
                i % 60
            );
            fs::write(proj.join("live.json"), live).expect("write newer live.json");
            fs::write(
                dir.join("flow.json"),
                r#"{"name":"deploy-flow","startAt":"plan","nodes":{"plan":{"nodeType":"acp"}}}"#,
            )
            .expect("write newer flow.json");
        }

        let state =
            AcpxModalState::open_at(Some(fx.runs_base.clone()), Some(fx.sessions_base.clone()));
        assert!(!state.extras.contains_key("run-001"));
        assert_eq!(
            state.ledger.answered_choice("waiting-run"),
            Some("ship")
        );
    }

    #[test]
    fn row_extra_reads_recorded_flow_path_without_requiring_file_to_exist() {
        let fx = write_fixture("completed");
        let missing_path = "/nonexistent/project-alpha/flows/ship.yaml";
        fs::write(
            fx.run_dir.join("manifest.json"),
            format!(r#"{{"flowPath":"{missing_path}"}}"#),
        )
        .expect("write manifest.json");

        let runs = bundle::list_runs(&fx.runs_base);
        let summary = runs.first().expect("one run");
        let extra = row_extra(summary);
        assert_eq!(extra.flow_path, Some(PathBuf::from(missing_path)));
    }

    #[test]
    fn row_extra_reads_session_record_ids_from_live_projections() {
        let fx = write_fixture("completed");
        fs::write(
            fx.run_dir.join("projections").join("live.json"),
            r#"{
                "runId": "run-001",
                "flowName": "deploy-flow",
                "runTitle": "Deploy Run",
                "status": "completed",
                "startedAt": "2025-03-02T10:00:00Z",
                "updatedAt": "2025-03-02T10:00:00Z",
                "sessionBindings": {
                    "b1": {
                        "bundleId": "bundle-alpha",
                        "agentName": "agent-one",
                        "acpxRecordId": "rec-100",
                        "acpSessionId": "session-1"
                    }
                }
            }"#,
        )
        .expect("write live.json");

        let runs = bundle::list_runs(&fx.runs_base);
        let summary = runs.first().expect("one run");
        let extra = row_extra(summary);
        assert_eq!(extra.record_ids, vec!["rec-100".to_string()]);
    }
}

#[cfg(test)]
mod gate_answer_target_tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};
    use std::fs;
    use tempfile::TempDir;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    /// A waiting run whose gate choice carries a pi-workflows answer target as
    /// its "flow file".
    fn write_piw_gate_fixture() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let runs_base = tmp.path().join("runs");
        let run_dir = runs_base.join("run-001");
        let proj = run_dir.join("projections");
        fs::create_dir_all(&proj).expect("create projections");
        fs::write(
            proj.join("live.json"),
            r#"{
                "runId": "run-001",
                "flowName": "piw-demo",
                "runTitle": "mixed demo",
                "status": "waiting",
                "startedAt": "2025-03-01T10:00:00Z",
                "updatedAt": "2025-03-01T10:01:00Z",
                "currentNode": "review",
                "waitingOn": "review"
            }"#,
        )
        .expect("write live.json");
        fs::write(
            run_dir.join("flow.json"),
            r#"{
                "name": "piw-demo",
                "startAt": "plan",
                "nodes": {
                    "plan": { "nodeType": "acp", "summary": "Draft plan" },
                    "review": { "nodeType": "checkpoint", "summary": "Decide" }
                },
                "edges": [ { "from": "plan", "to": "review" } ]
            }"#,
        )
        .expect("write flow.json");
        fs::write(
            proj.join("steps.json"),
            r#"[
                {
                    "attemptId": "review#1",
                    "nodeId": "review",
                    "nodeType": "acp",
                    "outcome": "ok",
                    "startedAt": "2025-03-01T10:00:30Z",
                    "finishedAt": "2025-03-01T10:00:40Z",
                    "output": {
                        "next": {
                            "Approve": "piw-answer://run-001/approve"
                        }
                    }
                }
            ]"#,
        )
        .expect("write steps.json");
        (tmp, runs_base)
    }

    #[test]
    fn answer_target_is_parsed_and_routed_not_launched() {
        let (_tmp, runs_base) = write_piw_gate_fixture();
        let run_dir = runs_base.join("run-001");

        // The target on the fixture's choice is a real answer target.
        assert_eq!(
            crate::piw::gate::parse_answer_target("piw-answer://run-001/approve"),
            Some(("run-001".to_string(), "approve".to_string()))
        );

        let mut state = AcpxModalState::open_at(Some(runs_base), None);
        assert!(state.open_run(&run_dir), "the mirrored-format folder opens");

        // 1 selects the gate choice, Enter confirms it.
        assert_eq!(state.handle_key(&key(KeyCode::Char('1'))), AcpxOutcome::Changed);
        let outcome = state.handle_key(&key(KeyCode::Enter));
        assert!(
            !matches!(outcome, AcpxOutcome::RunFlow { .. }),
            "an answer target must not launch a flow, got {outcome:?}"
        );
        assert_eq!(outcome, AcpxOutcome::Changed);
        // No mirror is running in this test process: the answer is refused
        // locally with a notice, exactly as with no server present.
        assert!(
            state
                .notice()
                .is_some_and(|n| n.contains("no workflow server is running")),
            "unexpected notice: {:?}",
            state.notice()
        );

        // Leaving the run is safe with no mirror running.
        state.release_open_mirror_run();
        assert!(state.answerers.is_empty());
    }

    #[test]
    fn cancel_open_mirror_run_without_mirror_is_a_no_op() {
        let (_tmp, runs_base) = write_piw_gate_fixture();
        let run_dir = runs_base.join("run-001");
        let mut state = AcpxModalState::open_at(Some(runs_base), None);
        assert!(state.open_run(&run_dir));
        assert!(!state.cancel_open_mirror_run());
    }
}

#[cfg(test)]
mod decision_flow_tests {
    use super::*;
    use crate::piw::gate::{DecisionDetail, DecisionRequest, GateKind, PiwGate, PiwGateChoice};
    use crossterm::event::KeyModifiers;
    use serde_json::json;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn gate() -> PiwGate {
        PiwGate {
            run_id: "run-1".to_string(),
            node_id: "gate".to_string(),
            attempt_id: "gate#1".to_string(),
            session_id: "sess-1".to_string(),
            kind: GateKind::Decision,
            request_id: "req-1".to_string(),
            revision: 1,
            question: "Deploy?".to_string(),
            choices: vec![
                PiwGateChoice {
                    key: "approve".to_string(),
                    label: "Approve".to_string(),
                    text_input: None,
                },
                PiwGateChoice {
                    key: "rework".to_string(),
                    label: "Request changes".to_string(),
                    text_input: Some("reason".to_string()),
                },
            ],
        }
    }

    fn request() -> DecisionRequest {
        DecisionRequest::Ready(DecisionDetail {
            presentation: json!({ "summary": "Ship it?", "blocks": [] }),
            choices: json!({
                "approve": { "label": "Approve" },
                "rework": {
                    "label": "Request changes",
                    "input": { "kind": "text", "name": "reason", "prompt": "Why?", "minLength": 3, "maxLength": 20 }
                },
            }),
        })
    }

    fn open_editor(state: &mut AcpxModalState) {
        let mut flow = DecisionFlow::new("run-1".to_string(), gate(), request());
        flow.begin_choice(1);
        state.decision = Some(flow);
    }

    #[test]
    fn open_flow_captures_keys_and_paste_before_modal_shortcuts() {
        let mut state = AcpxModalState::open_at(None, None);
        open_editor(&mut state);
        assert!(state.wants_esc(), "Esc must reach the flow, not close the modal");

        // `?` is text in the editor, not the help overlay.
        assert_eq!(state.handle_key(&key(KeyCode::Char('?'))), AcpxOutcome::Changed);
        assert!(!state.help_open);
        assert_eq!(state.handle_paste("ab\ncd"), AcpxOutcome::Changed);

        // Review, then confirm: with no workflow server the send is refused locally and nothing is queued.
        assert_eq!(state.handle_key(&key(KeyCode::Enter)), AcpxOutcome::Changed);
        assert_eq!(state.handle_key(&key(KeyCode::Enter)), AcpxOutcome::Changed);
        assert!(state.decision_answer.is_none());
        assert!(state.decision.is_some());

        // Esc leaves review, then the editor, then the flow; the modal itself stays open.
        state.handle_key(&key(KeyCode::Esc));
        state.handle_key(&key(KeyCode::Esc));
        assert!(state.decision.is_some());
        state.handle_key(&key(KeyCode::Esc));
        assert!(state.decision.is_none());
    }

    #[test]
    fn paste_without_a_reply_editor_is_ignored() {
        let mut state = AcpxModalState::open_at(None, None);
        assert_eq!(state.handle_paste("anything"), AcpxOutcome::Unchanged);
        let flow = DecisionFlow::new("run-1".to_string(), gate(), request());
        state.decision = Some(flow);
        // Browsing: paste is swallowed, never run as keys.
        assert_eq!(state.handle_paste("1\n"), AcpxOutcome::Unchanged);
        assert!(state.decision.is_some());
    }

}

#[cfg(test)]
mod preview_format_tests {
    use super::{result_value_lines, wrap_display_line};
    use serde_json::json;

}
