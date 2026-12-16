//! Workflows workbench: one overlay that ties the workflow_* modules together.
//!
//! Library -> Preview -> Configure (JSON review) -> Live Run, with Design drafts and the F4
//! inspector one key away. Navigation is the return stack in `workflow_navigation`; Esc pops it and
//! never touches a running flow.
//!
//! The controller does no launching, sending or clipboard work itself. Keys and paste return a
//! [`WorkbenchOutcome`] and the pager routes it: `Launch` starts PIW in the session cwd,
//! native gate continuations keep their own ACPX launcher, and `Replay` reuses the
//! `/acpx` replay view. Disk is read on open, on `r`, on Enter (one workflow source) and on the
//! one-second poll, never per frame.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use serde_json::Value;
use unicode_width::UnicodeWidthStr;

use crate::acpx::bundle::{self, Run};
use crate::piw::workbench_launch::WorkbenchLaunch;
use crate::render::line_utils::truncate_str;
use crate::theme::Theme;
use crate::views::acpx_modal::{AcpxModalState, AcpxOutcome, ReplayRequest};
use crate::views::modal_window::{
    self, ModalContentArea, ModalSizing, ModalWindowConfig, ModalWindowOutcome, ModalWindowState,
    Shortcut,
};
use crate::views::workflow_agent;
use crate::views::workflow_config::{
    WorkflowConfigEditor, WorkflowConfigOutcome, WorkflowConfigStyles,
};
use crate::views::workflow_design::{self, DesignMode};
use crate::views::workflow_library::{self, Entry, WorkflowLibrary};
use crate::views::workflow_live;
use crate::views::workflow_navigation::{Location, Navigation, Route};
use crate::views::workflow_preview;

/// Longest workflow source read for a preview.
const MAX_SOURCE_BYTES: u64 = 600 * 1024;
const PAGE: usize = 8;
/// Route id while a launched run has not produced a run directory yet.
const PENDING_RUN: &str = "starting";
/// Route name for the design form (it reuses the `Configure` route).
const DESIGN_ROUTE_PREFIX: &str = "design:";

type Out = WorkbenchOutcome;

/// What the pager must do after a key, paste or mouse event.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkbenchOutcome {
    Unchanged,
    Changed,
    /// Close the workbench.
    Close,
    NativeFlow {
        flow_file: PathBuf,
        input_json: String,
    },
    /// Launch a discovered PIW workflow using its reviewed inputs.
    Launch {
        flow_file: PathBuf,
        input_json: Option<String>,
    },
    /// Put this text in the composer as an editable draft and close. Never sent.
    Draft(String),
    /// Replay a step's worker session; the workbench is parked and comes back on Esc.
    Replay(ReplayRequest),
    /// Copy text to the clipboard.
    Copy(String),
}

struct PreviewState {
    entry: Entry,
    source: Result<String, String>,
    /// Preview lines for the width they were built at.
    cache: Option<(usize, Vec<String>)>,
    scroll: usize,
}

struct LiveView {
    run: Run,
    selected: usize,
    follow: bool,
    /// First rendered line, kept between frames so the selected step stays visible.
    scroll: usize,
    /// Manual scroll (J / K) that overrides keeping the selection in view until the next step move.
    manual: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DesignField {
    Name,
    Intent,
}

struct DesignForm {
    source: Option<Entry>,
    name: String,
    name_locked: bool,
    intent: String,
    field: DesignField,
    error: Option<String>,
}

impl DesignForm {
    fn mode(&self) -> DesignMode {
        match &self.source {
            None => DesignMode::New,
            Some(entry) if entry.name == self.name => DesignMode::Revise,
            Some(_) => DesignMode::Duplicate,
        }
    }

    fn active_text(&mut self) -> &mut String {
        match self.field {
            DesignField::Name => &mut self.name,
            DesignField::Intent => &mut self.intent,
        }
    }
}

pub struct WorkbenchState {
    pub window: ModalWindowState,
    cwd: PathBuf,
    runs_base: Option<PathBuf>,
    nav: Navigation,
    library: WorkflowLibrary,
    home: PathBuf,
    searching: bool,
    library_scroll: usize,
    preview: Option<PreviewState>,
    config: Option<WorkflowConfigEditor>,
    config_entry: Option<Entry>,
    /// Last reviewed input per workflow, so backing out of Configure keeps it.
    saved_inputs: HashMap<String, Value>,
    live: Option<LiveView>,
    design: Option<DesignForm>,
    inspector: Option<Box<AcpxModalState>>,
    launch: Option<WorkbenchLaunch>,
    awaiting: bool,
    notice: Option<String>,
}

impl WorkbenchState {
    /// Open on the library, discovering workflows under `cwd` and the home directory.
    pub fn open(cwd: PathBuf) -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        Self::open_with(cwd, home, bundle::runs_base())
    }

    pub fn open_with(cwd: PathBuf, home: PathBuf, runs_base: Option<PathBuf>) -> Self {
        let library = WorkflowLibrary::new(workflow_library::discover(&cwd, &home));
        let mut nav = Navigation::new();
        nav.push(Location::new(Route::Library));
        Self {
            window: ModalWindowState::new(),
            cwd,
            runs_base,
            nav,
            library,
            home,
            searching: false,
            library_scroll: 0,
            preview: None,
            config: None,
            config_entry: None,
            saved_inputs: HashMap::new(),
            live: None,
            design: None,
            inspector: None,
            launch: None,
            awaiting: false,
            notice: None,
        }
    }

    pub fn set_notice(&mut self, text: String) {
        self.notice = Some(text);
    }

    /// Called as the workbench is dropped, so the mirror stops watching an inspected run.
    pub fn release(&mut self) {
        if let Some(inspector) = self.inspector.as_mut() {
            inspector.release_open_mirror_run();
        }
    }

    pub fn report_copy(&mut self, delivery: &crate::clipboard::CopyDelivery) {
        match self.inspector.as_mut() {
            Some(inspector) => inspector.report_copy(delivery),
            None => self.notice = Some(delivery.toast_message().into_owned()),
        }
    }

    pub fn route(&self) -> Route {
        self.nav
            .current()
            .map(|location| location.route.clone())
            .unwrap_or(Route::Library)
    }

    pub fn launch_piw(&mut self, workflow: PathBuf, input_json: Option<String>) {
        self.launch = Some(WorkbenchLaunch::start(
            self.cwd.clone(),
            workflow,
            input_json,
        ));
    }

    fn accept_launch(&mut self, result: Result<PathBuf, String>) {
        self.awaiting = false;
        match result {
            Ok(dir) if self.focus_run(&dir) => return,
            Ok(_) => {}
            Err(error) => self.notice = Some(error),
        }
        self.launch = None;
        self.drop_pending_route();
    }

    /// Show this run's live view. Returns false (with a notice) when it cannot be read.
    pub fn focus_run(&mut self, dir: &Path) -> bool {
        match bundle::load_run(dir) {
            Ok(run) => {
                let run_id = run.summary.run_id.clone();
                let selected = run.steps.len().saturating_sub(1);
                self.live = Some(LiveView {
                    run,
                    selected,
                    follow: true,
                    scroll: 0,
                    manual: None,
                });
                self.awaiting = false;
                let on_live = matches!(
                    self.nav.current().map(|location| &location.route),
                    Some(Route::LiveRun { .. })
                );
                if on_live {
                    if let Some(location) = self.nav.current_mut() {
                        location.route = Route::LiveRun { run_id };
                    }
                } else {
                    self.nav.push(Location::new(Route::LiveRun { run_id }));
                }
                true
            }
            Err(err) => {
                self.notice = Some(format!("cannot open run: {err}"));
                false
            }
        }
    }

    /// The one-second tick. True when something visible changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(inspector) = self.inspector.as_mut() {
            changed |= inspector.poll();
        }
        if self.awaiting
            && let Some(result) = self.launch.as_mut().and_then(WorkbenchLaunch::poll)
        {
            self.accept_launch(result);
            changed = true;
        }
        if let Some(live) = self.live.as_mut()
            && matches!(
                live.run.summary.status,
                bundle::RunStatus::Running
                    | bundle::RunStatus::Waiting
                    | bundle::RunStatus::Unknown
            )
            && bundle::refresh(&mut live.run)
        {
            if live.follow {
                live.selected = live.run.steps.len().saturating_sub(1);
            }
            changed = true;
        }
        changed
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        if key.kind == KeyEventKind::Release {
            return Out::Unchanged;
        }
        let had_notice = self.notice.take().is_some();
        let outcome = self.dispatch_key(key);
        if outcome == Out::Unchanged && had_notice {
            Out::Changed
        } else {
            outcome
        }
    }

    pub fn handle_paste(&mut self, text: &str) -> WorkbenchOutcome {
        if let Some(inspector) = self.inspector.as_mut() {
            let outcome = inspector.handle_paste(text);
            return self.map_inspector(outcome);
        }
        if let Some(form) = self.design.as_mut() {
            let cleaned = clean_paste(text, form.field == DesignField::Intent);
            if cleaned.is_empty() {
                return Out::Unchanged;
            }
            form.active_text().push_str(&cleaned);
            form.error = None;
            return Out::Changed;
        }
        match self.route() {
            Route::Configure { .. } => match self.config.as_mut() {
                Some(editor) => config_changed(editor.paste(text)),
                None => Out::Unchanged,
            },
            Route::Library if self.searching => {
                let cleaned = clean_paste(text, false);
                if cleaned.is_empty() {
                    return Out::Unchanged;
                }
                let query = format!("{}{cleaned}", self.library.query());
                self.library.set_query(query);
                Out::Changed
            }
            _ => Out::Unchanged,
        }
    }

    pub fn handle_mouse(&mut self, mouse: &MouseEvent) -> WorkbenchOutcome {
        if let Some(inspector) = self.inspector.as_mut() {
            let outcome = inspector.handle_mouse(mouse);
            return self.map_inspector(outcome);
        }
        match modal_window::handle_modal_mouse(
            &mut self.window,
            mouse.kind,
            mouse.column,
            mouse.row,
        ) {
            ModalWindowOutcome::CloseRequested => Out::Close,
            ModalWindowOutcome::Unhandled => {
                let down = match mouse.kind {
                    MouseEventKind::ScrollDown => true,
                    MouseEventKind::ScrollUp => false,
                    _ => return Out::Unchanged,
                };
                self.wheel(down)
            }
            _ => Out::Changed,
        }
    }

    fn wheel(&mut self, down: bool) -> WorkbenchOutcome {
        match self.route() {
            Route::Library if self.design.is_none() => {
                if down {
                    self.library.select_page(1, true);
                } else {
                    self.library.select_page(1, false);
                }
                Out::Changed
            }
            Route::Preview { .. } => {
                self.scroll_preview(if down { 3 } else { -3 });
                Out::Changed
            }
            Route::LiveRun { .. } => self.move_step(if down { 1 } else { -1 }),
            _ => Out::Unchanged,
        }
    }

    // ---- key routing -------------------------------------------------------------------------

    fn dispatch_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        if let Some(inspector) = self.inspector.as_mut() {
            if key.code == KeyCode::Esc && !inspector.wants_esc() {
                return self.close_inspector();
            }
            let outcome = inspector.handle_key(key);
            return self.map_inspector(outcome);
        }
        if self.design.is_some() {
            return self.design_key(key);
        }
        match self.route() {
            Route::Library => self.library_key(key),
            Route::Preview { .. } => self.preview_key(key),
            Route::Configure { .. } => self.config_key(key),
            Route::LiveRun { .. } => self.live_key(key),
            Route::Agent { .. } | Route::Inspector { .. } => self.back(),
        }
    }

    /// Esc: pop the return stack. An empty stack closes the workbench.
    fn back(&mut self) -> WorkbenchOutcome {
        if matches!(self.route(), Route::LiveRun { .. }) {
            self.awaiting = false;
            self.launch = None;
            self.live = None;
        }
        match self.nav.back() {
            Some(_) => Out::Changed,
            None => Out::Close,
        }
    }

    fn drop_pending_route(&mut self) {
        if matches!(
            self.nav.current().map(|l| &l.route),
            Some(Route::LiveRun { run_id }) if run_id == PENDING_RUN
        ) {
            self.nav.back();
        }
    }

    fn library_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        if self.searching {
            return self.search_key(key);
        }
        let plain = is_plain(key);
        match key.code {
            KeyCode::Esc => self.back(),
            KeyCode::Char('/') if plain => {
                self.searching = true;
                Out::Changed
            }
            KeyCode::Down | KeyCode::Char('j') if plain => {
                self.library.select_next();
                Out::Changed
            }
            KeyCode::Up | KeyCode::Char('k') if plain => {
                self.library.select_previous();
                Out::Changed
            }
            KeyCode::Home | KeyCode::Char('g') if plain => {
                self.library.select_first();
                Out::Changed
            }
            KeyCode::End | KeyCode::Char('G') if plain => {
                self.library.select_last();
                Out::Changed
            }
            KeyCode::PageDown => {
                self.library.select_page(PAGE, true);
                Out::Changed
            }
            KeyCode::PageUp => {
                self.library.select_page(PAGE, false);
                Out::Changed
            }
            KeyCode::Enter => self.open_preview(),
            KeyCode::Char('n') if plain => self.open_design(None, DesignMode::New),
            KeyCode::Char('e') if plain => {
                let entry = self.library.selected_entry().cloned();
                self.open_design(entry, DesignMode::Revise)
            }
            KeyCode::Char('d') if plain => {
                let entry = self.library.selected_entry().cloned();
                self.open_design(entry, DesignMode::Duplicate)
            }
            KeyCode::Char('l') if plain => self.open_latest_run(),
            KeyCode::Char('r') if plain => {
                self.library
                    .set_entries(workflow_library::discover(&self.cwd, &self.home));
                self.notice = Some(format!("{} workflows", self.library.entries().len()));
                Out::Changed
            }
            KeyCode::F(4) => self.open_inspector(None),
            _ => Out::Unchanged,
        }
    }

    fn search_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        let plain = is_plain(key);
        match key.code {
            KeyCode::Esc => {
                self.library.clear_query();
                self.searching = false;
                Out::Changed
            }
            KeyCode::Enter => {
                self.searching = false;
                Out::Changed
            }
            KeyCode::Backspace => {
                self.library.pop_query_char();
                Out::Changed
            }
            KeyCode::Down => {
                self.library.select_next();
                Out::Changed
            }
            KeyCode::Up => {
                self.library.select_previous();
                Out::Changed
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.library.clear_query();
                Out::Changed
            }
            KeyCode::Char(ch) if plain && !ch.is_control() => {
                self.library.push_query_char(ch);
                Out::Changed
            }
            _ => Out::Unchanged,
        }
    }

    fn open_preview(&mut self) -> WorkbenchOutcome {
        let Some(entry) = self.library.selected_entry().cloned() else {
            return Out::Unchanged;
        };
        let source = preview_source(&self.cwd, &entry.path);
        let name = entry.name.clone();
        self.preview = Some(PreviewState {
            entry,
            source,
            cache: None,
            scroll: 0,
        });
        self.nav
            .push(Location::new(Route::Preview { workflow: name }));
        Out::Changed
    }

    fn scroll_preview(&mut self, delta: isize) {
        if let Some(preview) = self.preview.as_mut() {
            preview.scroll = preview.scroll.saturating_add_signed(delta);
        }
    }

    fn preview_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        let plain = is_plain(key);
        match key.code {
            KeyCode::Esc => self.back(),
            KeyCode::Down | KeyCode::Char('j') if plain => {
                self.scroll_preview(1);
                Out::Changed
            }
            KeyCode::Up | KeyCode::Char('k') if plain => {
                self.scroll_preview(-1);
                Out::Changed
            }
            KeyCode::PageDown => {
                self.scroll_preview(PAGE as isize);
                Out::Changed
            }
            KeyCode::PageUp => {
                self.scroll_preview(-(PAGE as isize));
                Out::Changed
            }
            KeyCode::Home | KeyCode::Char('g') if plain => {
                self.scroll_preview(isize::MIN / 2);
                Out::Changed
            }
            KeyCode::Enter | KeyCode::Char('c') if plain => self.open_config(),
            KeyCode::Char('e') if plain => {
                let entry = self.preview.as_ref().map(|p| p.entry.clone());
                self.open_design(entry, DesignMode::Revise)
            }
            KeyCode::Char('d') if plain => {
                let entry = self.preview.as_ref().map(|p| p.entry.clone());
                self.open_design(entry, DesignMode::Duplicate)
            }
            KeyCode::F(4) => self.open_inspector(None),
            _ => Out::Unchanged,
        }
    }

    fn open_config(&mut self) -> WorkbenchOutcome {
        let Some(entry) = self.preview.as_ref().map(|p| p.entry.clone()) else {
            return Out::Unchanged;
        };
        let accepted = self
            .preview
            .as_ref()
            .and_then(|p| p.source.as_deref().ok())
            .map(super::workflow_inputs::keys)
            .unwrap_or_default();
        let mut editor = WorkflowConfigEditor::new(entry.name.clone(), accepted);
        if let Some(input) = self.saved_inputs.get(&entry.name) {
            editor = editor.with_initial_input(input.clone());
        }
        let name = entry.name.clone();
        self.config = Some(editor);
        self.config_entry = Some(entry);
        self.nav
            .push(Location::new(Route::Configure { workflow: name }));
        Out::Changed
    }

    fn config_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        let Some(editor) = self.config.as_mut() else {
            return self.back();
        };
        let outcome = editor.key(*key);
        let input = Value::Object(editor.input().clone());
        match outcome {
            WorkflowConfigOutcome::Unchanged => Out::Unchanged,
            WorkflowConfigOutcome::Changed => Out::Changed,
            WorkflowConfigOutcome::Cancelled => {
                if let Some(entry) = self.config_entry.as_ref() {
                    self.saved_inputs.insert(entry.name.clone(), input);
                }
                self.config = None;
                self.back()
            }
            WorkflowConfigOutcome::Approved(value) => {
                let Some(entry) = self.config_entry.take() else {
                    return Out::Changed;
                };
                self.saved_inputs.insert(entry.name.clone(), input);
                self.config = None;
                let input_json = match &value {
                    Value::Object(map) if map.is_empty() => None,
                    other => Some(other.to_string()),
                };
                // Leave Configure so Esc from the live view returns to the preview.
                self.nav.back();
                self.begin_launch();
                Out::Launch {
                    flow_file: entry.path,
                    input_json,
                }
            }
        }
    }

    fn begin_launch(&mut self) {
        self.live = None;
        self.awaiting = true;
        self.nav.push(Location::new(Route::LiveRun {
            run_id: PENDING_RUN.to_string(),
        }));
    }

    fn open_latest_run(&mut self) -> WorkbenchOutcome {
        let runs = crate::piw::runtime::list_runs_with_mirror(self.runs_base.as_deref());
        match runs.first().map(|run| run.dir.clone()) {
            Some(dir) => {
                self.focus_run(&dir);
            }
            None => self.notice = Some("no runs yet".to_string()),
        }
        Out::Changed
    }

    fn live_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        let plain = is_plain(key);
        match key.code {
            KeyCode::Esc => self.back(),
            KeyCode::Down | KeyCode::Char('j') if plain => self.move_step(1),
            KeyCode::Up | KeyCode::Char('k') if plain => self.move_step(-1),
            KeyCode::PageDown => self.move_step(PAGE as isize),
            KeyCode::PageUp => self.move_step(-(PAGE as isize)),
            KeyCode::Home | KeyCode::Char('g') if plain => self.move_step(isize::MIN / 2),
            KeyCode::End | KeyCode::Char('G') if plain => {
                if let Some(live) = self.live.as_mut() {
                    live.follow = true;
                    live.selected = live.run.steps.len().saturating_sub(1);
                    live.manual = None;
                }
                Out::Changed
            }
            KeyCode::Char('J') if plain => self.scroll_live(PAGE as isize),
            KeyCode::Char('K') if plain => self.scroll_live(-(PAGE as isize)),
            KeyCode::Char('f') if plain => {
                if let Some(live) = self.live.as_mut() {
                    live.follow = !live.follow;
                    if live.follow {
                        live.selected = live.run.steps.len().saturating_sub(1);
                    }
                }
                Out::Changed
            }
            KeyCode::F(4) | KeyCode::Char('i') if plain || key.code == KeyCode::F(4) => {
                let dir = self.live.as_ref().map(|l| l.run.summary.dir.clone());
                self.open_inspector(dir)
            }
            // `d` goes straight to the run's waiting decision: open the inspector, then let it
            // handle the same key. Without a waiting decision the inspector stays on the run.
            KeyCode::Char('d') if plain => {
                let dir = self.live.as_ref().map(|l| l.run.summary.dir.clone());
                if dir.is_none() {
                    return Out::Unchanged;
                }
                self.open_inspector(dir);
                match self.inspector.as_mut() {
                    Some(inspector) => {
                        let outcome = inspector.handle_key(key);
                        match self.map_inspector(outcome) {
                            Out::Unchanged => Out::Changed,
                            other => other,
                        }
                    }
                    None => Out::Changed,
                }
            }
            KeyCode::Char('r') if plain => match self.live.as_ref() {
                Some(live) => match workflow_agent::replay(&live.run, live.selected) {
                    Some(request) => Out::Replay(request),
                    None => {
                        self.notice = Some("this step has no recorded session".to_string());
                        Out::Changed
                    }
                },
                None => Out::Unchanged,
            },
            KeyCode::Char('a') if plain => self.ask_agent(),
            _ => Out::Unchanged,
        }
    }

    fn move_step(&mut self, delta: isize) -> WorkbenchOutcome {
        let Some(live) = self.live.as_mut() else {
            return Out::Unchanged;
        };
        let last = live.run.steps.len().saturating_sub(1);
        let next = live.selected.saturating_add_signed(delta).min(last);
        live.manual = None;
        live.follow = next == last && live.follow;
        if next == live.selected {
            return Out::Changed;
        }
        live.selected = next;
        Out::Changed
    }

    fn scroll_live(&mut self, delta: isize) -> WorkbenchOutcome {
        if let Some(live) = self.live.as_mut() {
            live.manual = Some(
                live.manual
                    .unwrap_or(live.scroll)
                    .saturating_add_signed(delta),
            );
        }
        Out::Changed
    }

    fn ask_agent(&mut self) -> WorkbenchOutcome {
        let Some(live) = self.live.as_ref() else {
            return Out::Unchanged;
        };
        let source = bundle::flow_path(&live.run.summary.dir);
        let step = (!live.run.steps.is_empty()).then_some(live.selected);
        Out::Draft(workflow_agent::agent_prompt(
            &live.run.summary.flow_name,
            source.as_deref(),
            Some(&live.run),
            step,
            "",
        ))
    }

    // ---- F4 inspector ------------------------------------------------------------------------

    fn open_inspector(&mut self, dir: Option<PathBuf>) -> WorkbenchOutcome {
        let mut state = AcpxModalState::open();
        let run_id = match dir.as_deref() {
            Some(dir) => {
                state.open_run(dir);
                self.live
                    .as_ref()
                    .map(|l| l.run.summary.run_id.clone())
                    .unwrap_or_else(|| "run".to_string())
            }
            None => "ledger".to_string(),
        };
        self.nav.push(Location::new(Route::Inspector { run_id }));
        self.inspector = Some(Box::new(state));
        Out::Changed
    }

    fn close_inspector(&mut self) -> WorkbenchOutcome {
        self.release();
        self.inspector = None;
        if matches!(
            self.nav.current().map(|l| &l.route),
            Some(Route::Inspector { .. })
        ) {
            self.nav.back();
        }
        Out::Changed
    }

    fn map_inspector(&mut self, outcome: AcpxOutcome) -> WorkbenchOutcome {
        match outcome {
            AcpxOutcome::Unchanged => Out::Unchanged,
            AcpxOutcome::Changed => Out::Changed,
            AcpxOutcome::Close => self.close_inspector(),
            AcpxOutcome::Copy(text) => Out::Copy(text),
            AcpxOutcome::Replay(request) => Out::Replay(request),
            AcpxOutcome::RunFlow {
                flow_file,
                input_json,
            } => {
                self.close_inspector();
                Out::NativeFlow {
                    flow_file,
                    input_json,
                }
            }
        }
    }

    // ---- design ------------------------------------------------------------------------------

    fn open_design(&mut self, entry: Option<Entry>, mode: DesignMode) -> WorkbenchOutcome {
        let form = match (mode, entry) {
            (DesignMode::New, _) => DesignForm {
                source: None,
                name: String::new(),
                name_locked: false,
                intent: String::new(),
                field: DesignField::Name,
                error: None,
            },
            (DesignMode::Revise, Some(entry)) => DesignForm {
                name: entry.name.clone(),
                source: Some(entry),
                name_locked: true,
                intent: String::new(),
                field: DesignField::Intent,
                error: None,
            },
            (DesignMode::Duplicate, Some(entry)) => DesignForm {
                name: format!("{}-copy", entry.name),
                source: Some(entry),
                name_locked: false,
                intent: String::new(),
                field: DesignField::Name,
                error: None,
            },
            (_, None) => {
                self.notice = Some("select a workflow first".to_string());
                return Out::Changed;
            }
        };
        let route = Route::Configure {
            workflow: format!("{DESIGN_ROUTE_PREFIX}{}", mode.label()),
        };
        self.design = Some(form);
        self.nav.push(Location::new(route));
        Out::Changed
    }

    fn design_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let newline_modifier = key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT);
        let Some(form) = self.design.as_mut() else {
            return Out::Unchanged;
        };
        match key.code {
            KeyCode::Esc => {
                self.design = None;
                self.back()
            }
            KeyCode::Tab | KeyCode::BackTab => {
                if form.name_locked {
                    return Out::Unchanged;
                }
                form.field = match form.field {
                    DesignField::Name => DesignField::Intent,
                    DesignField::Intent => DesignField::Name,
                };
                Out::Changed
            }
            KeyCode::Enter if form.field == DesignField::Intent && newline_modifier => {
                form.intent.push('\n');
                Out::Changed
            }
            KeyCode::Char('j') if ctrl && form.field == DesignField::Intent => {
                form.intent.push('\n');
                Out::Changed
            }
            KeyCode::Enter => match form.field {
                DesignField::Name => {
                    form.field = DesignField::Intent;
                    Out::Changed
                }
                DesignField::Intent => self.submit_design(),
            },
            KeyCode::Backspace => {
                if form.field == DesignField::Name && form.name_locked {
                    return Out::Unchanged;
                }
                form.error = None;
                form.active_text().pop();
                Out::Changed
            }
            KeyCode::Char('u') if ctrl => {
                if form.field == DesignField::Name && form.name_locked {
                    return Out::Unchanged;
                }
                form.active_text().clear();
                Out::Changed
            }
            KeyCode::Char(ch) if is_plain(key) && !ch.is_control() => {
                if form.field == DesignField::Name && form.name_locked {
                    return Out::Unchanged;
                }
                form.error = None;
                form.active_text().push(ch);
                Out::Changed
            }
            _ => Out::Unchanged,
        }
    }

    fn submit_design(&mut self) -> WorkbenchOutcome {
        let Some(form) = self.design.as_mut() else {
            return Out::Unchanged;
        };
        let existing: Vec<&str> = self
            .library
            .entries()
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        let name = form.name.trim().to_string();
        let source = form.source.as_ref().map(|entry| entry.path.clone());
        let result = workflow_design::check_overwrite(form.mode(), &name, &existing)
            .and_then(|()| workflow_design::design_prompt(&name, source.as_deref(), &form.intent));
        match result {
            Ok(prompt) => Out::Draft(prompt),
            Err(message) => {
                form.error = Some(message);
                Out::Changed
            }
        }
    }

    // ---- presentation ------------------------------------------------------------------------

    fn title(&self) -> String {
        if self.inspector.is_some() {
            return "Workflows · Inspector".to_string();
        }
        match self.route() {
            Route::Library => "Workflows".to_string(),
            Route::Preview { workflow } => format!("Workflows › {workflow}"),
            Route::Configure { workflow } => match workflow.strip_prefix(DESIGN_ROUTE_PREFIX) {
                Some(mode) => format!("Workflows › design ({mode})"),
                None => format!("Workflows › {workflow} › launch"),
            },
            Route::LiveRun { run_id } => {
                if run_id == PENDING_RUN {
                    "Workflows › live run (starting)".to_string()
                } else {
                    "Workflows › live run".to_string()
                }
            }
            Route::Agent { .. } | Route::Inspector { .. } => "Workflows".to_string(),
        }
    }

    fn shortcut_labels(&self) -> Vec<String> {
        let labels: &[&str] = if self.design.is_some() {
            &[
                "Tab field",
                "Enter next / draft",
                "Alt+Enter newline",
                "Esc back",
            ]
        } else {
            match self.route() {
                Route::Library if self.searching => &["type to filter", "Enter keep", "Esc clear"],
                Route::Library => &[
                    "Enter preview",
                    "/ search",
                    "n new",
                    "e edit",
                    "d duplicate",
                    "l latest run",
                    "F4 ledger",
                    "Esc close",
                ],
                Route::Preview { .. } => &[
                    "Enter review inputs",
                    "j/k scroll",
                    "e edit",
                    "d duplicate",
                    "Esc back",
                ],
                Route::Configure { .. } => &["Follow the input editor below"],
                Route::LiveRun { .. } => &[
                    "j/k step",
                    "f follow",
                    "d decide",
                    "i/F4 inspect",
                    "r replay step",
                    "a ask agent",
                    "Esc back",
                ],
                Route::Agent { .. } | Route::Inspector { .. } => &["Esc back"],
            }
        };
        labels.iter().map(|label| (*label).to_string()).collect()
    }
}

fn is_plain(key: &KeyEvent) -> bool {
    !key.modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER)
}

fn config_changed(outcome: WorkflowConfigOutcome) -> WorkbenchOutcome {
    match outcome {
        WorkflowConfigOutcome::Unchanged => Out::Unchanged,
        _ => Out::Changed,
    }
}

fn clean_paste(text: &str, multiline: bool) -> String {
    text.replace("\r\n", "\n")
        .chars()
        .filter_map(|ch| match ch {
            '\n' | '\r' if multiline => Some('\n'),
            '\n' | '\r' => Some(' '),
            '\t' => Some(' '),
            ch if ch.is_control() => None,
            ch => Some(ch),
        })
        .collect()
}

// Follow one local default re-export (e.g. .pi/workflows/scouts.workflow.ts).
// Keep the discovery file's input hints. Never evaluate TypeScript for preview.
fn preview_source(cwd: &Path, path: &Path) -> Result<String, String> {
    let mut source = read_source(path)?;
    let target = source.lines().find_map(|line| {
        let spec = line
            .trim()
            .strip_prefix("export { default } from ")?
            .trim_end_matches(';');
        let spec = spec.strip_prefix('"')?.strip_suffix('"')?;
        if !spec.starts_with('.') || !spec.ends_with(".workflow.ts") {
            return None;
        }
        let file = path.parent()?.join(spec).canonicalize().ok()?;
        (file.starts_with(cwd.canonicalize().ok()?) && file.is_file()).then_some(file)
    });
    if let Some(target) = target {
        source.push('\n');
        source.push_str(&read_source(&target)?);
    }
    Ok(source)
}

fn read_source(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

// ---- rendering --------------------------------------------------------------------------------

pub fn render_workbench_modal(
    buf: &mut Buffer,
    full_area: Rect,
    state: &mut WorkbenchState,
    compact: bool,
) {
    if full_area.width == 0 || full_area.height == 0 {
        return;
    }
    if let Some(inspector) = state.inspector.as_mut() {
        crate::views::acpx_modal::render_acpx_modal(buf, full_area, inspector, compact);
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
    let title = state.title();
    let labels = state.shortcut_labels();
    let shortcuts: Vec<Shortcut<'_>> = labels
        .iter()
        .map(|label| Shortcut {
            label: label.as_str(),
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

    let blank = Style::default().fg(theme.text_primary).bg(theme.bg_base);
    for y in full_area.y..full_area.y + full_area.height {
        buf.set_stringn(
            full_area.x,
            y,
            " ".repeat(full_area.width as usize),
            full_area.width as usize,
            blank,
        );
    }
    let Some(ModalContentArea { content, .. }) =
        modal_window::render_modal_window(buf, full_area, &mut state.window, &config, &theme)
    else {
        return;
    };
    if content.height < 3 || content.width < 20 {
        return;
    }

    // The last row is reserved for a one-line notice.
    let body = Rect::new(content.x, content.y, content.width, content.height - 1);
    if state.design.is_some() {
        state.render_design(buf, body, &theme);
    } else {
        match state.route() {
            Route::Library => state.render_library(buf, body, &theme),
            Route::Preview { .. } => state.render_preview(buf, body, &theme),
            Route::Configure { .. } => state.render_config(buf, body, &theme),
            Route::LiveRun { .. } => state.render_live(buf, body, &theme),
            Route::Agent { .. } | Route::Inspector { .. } => {}
        }
    }
    if let Some(notice) = state.notice.as_deref() {
        put(
            buf,
            content.x,
            content.y + content.height - 1,
            content.width,
            notice,
            Style::default().fg(theme.warning),
        );
    }
}

fn put(buf: &mut Buffer, x: u16, y: u16, width: u16, text: &str, style: Style) {
    if width == 0 {
        return;
    }
    let clipped = truncate_str(text, width as usize);
    buf.set_stringn(x, y, clipped, width as usize, style);
}

/// A full-width row so a selection background reaches the right edge.
fn put_row(buf: &mut Buffer, x: u16, y: u16, width: u16, text: &str, style: Style) {
    let clipped = truncate_str(text, width as usize);
    let used = UnicodeWidthStr::width(clipped.as_str());
    let padded = format!(
        "{clipped}{}",
        " ".repeat((width as usize).saturating_sub(used))
    );
    buf.set_stringn(x, y, padded, width as usize, style);
}

impl WorkbenchState {
    fn render_library(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let text = Style::default().fg(theme.text_primary);
        let dim = Style::default().fg(theme.gray);
        let mut y = area.y;
        put(
            buf,
            area.x,
            y,
            area.width,
            &format!(
                "{} workflows · .pi/workflows and ~/.pi/agent/workflows",
                self.library.entries().len()
            ),
            dim,
        );
        y += 1;
        if self.searching || !self.library.query().is_empty() {
            let cursor = if self.searching { "▏" } else { "" };
            put(
                buf,
                area.x,
                y,
                area.width,
                &format!("/ {}{cursor}", self.library.query()),
                Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(Modifier::BOLD),
            );
            y += 1;
        }
        y += 1;
        let end = area.y + area.height;
        if y >= end {
            return;
        }
        if let Some(empty) = self.library.empty_state() {
            put(buf, area.x, y, area.width, empty.message(), dim);
            return;
        }
        let rows = (end - y) as usize;
        self.library_scroll = self.library.scroll_offset(self.library_scroll, rows);
        let selected = self.library.selected_index();
        for (index, entry) in self
            .library
            .visible()
            .enumerate()
            .skip(self.library_scroll)
            .take(rows)
        {
            let is_selected = selected == Some(index);
            let marker = if is_selected { "›" } else { " " };
            let row = format!(
                "{marker} {:<30} {:<8} {}",
                entry.name,
                entry.source,
                entry.path.display()
            );
            let mut style = text;
            if is_selected {
                style = style.bg(theme.bg_highlight).add_modifier(Modifier::BOLD);
            }
            let row_y = y + (index - self.library_scroll) as u16;
            put_row(buf, area.x, row_y, area.width, &row, style);
        }
    }

    fn render_preview(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let text = Style::default().fg(theme.text_primary);
        let Some(preview) = self.preview.as_mut() else {
            return;
        };
        put(
            buf,
            area.x,
            area.y,
            area.width,
            &format!("{} · {}", preview.entry.name, preview.entry.path.display()),
            Style::default().fg(theme.gray),
        );
        let body_top = area.y + 2;
        if body_top >= area.y + area.height {
            return;
        }
        let rows = (area.y + area.height - body_top) as usize;
        let width = area.width as usize;
        let lines: &Vec<String> = match &preview.source {
            Err(message) => {
                put(
                    buf,
                    area.x,
                    body_top,
                    area.width,
                    message,
                    Style::default().fg(theme.accent_error),
                );
                return;
            }
            Ok(source) => {
                if preview.cache.as_ref().is_none_or(|(w, _)| *w != width) {
                    preview.cache = Some((width, workflow_preview::preview(source, width)));
                }
                match &preview.cache {
                    Some((_, lines)) => lines,
                    None => return,
                }
            }
        };
        let max_scroll = lines.len().saturating_sub(rows);
        let scroll = preview.scroll.min(max_scroll);
        preview.scroll = scroll;
        for (offset, line) in lines.iter().skip(scroll).take(rows).enumerate() {
            let style = if offset + scroll == 0 {
                text.add_modifier(Modifier::BOLD)
            } else {
                text
            };
            put(
                buf,
                area.x,
                body_top + offset as u16,
                area.width,
                line,
                style,
            );
        }
    }

    fn render_config(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let Some(editor) = self.config.as_ref() else {
            return;
        };
        let styles = WorkflowConfigStyles {
            base: Style::default().fg(theme.text_primary),
            title: Style::default()
                .fg(theme.text_primary)
                .add_modifier(Modifier::BOLD),
            dim: Style::default().fg(theme.gray),
            accent: Style::default().fg(theme.accent_running),
            warning: Style::default().fg(theme.warning),
            error: Style::default().fg(theme.accent_error),
            cursor: Style::default().add_modifier(Modifier::REVERSED),
        };
        editor.render(area, buf, &styles);
    }

    fn render_live(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let dim = Style::default().fg(theme.gray);
        let Some(live) = self.live.as_mut() else {
            let text = if self.awaiting {
                "Starting the run… Esc leaves this view; the run keeps going."
            } else {
                "No run selected. Press Esc, then l for the latest run."
            };
            put(buf, area.x, area.y, area.width, text, dim);
            return;
        };
        let lines = workflow_live::live_lines(&live.run, live.selected, area.width as usize, theme);
        let rows = area.height as usize;
        let selected_line = lines.iter().position(|line| {
            line.spans
                .first()
                .is_some_and(|span| span.content.starts_with('›'))
        });
        let max_scroll = lines.len().saturating_sub(rows);
        let scroll = match live.manual {
            Some(manual) => manual.min(max_scroll),
            None => {
                let mut scroll = live.scroll;
                if let Some(index) = selected_line {
                    if index < scroll {
                        scroll = index;
                    } else if index >= scroll + rows {
                        scroll = index + 1 - rows;
                    }
                }
                scroll.min(max_scroll)
            }
        };
        live.scroll = scroll;
        if live.manual.is_some() {
            live.manual = Some(scroll);
        }
        for (offset, line) in lines.iter().skip(scroll).take(rows).enumerate() {
            buf.set_line(area.x, area.y + offset as u16, line, area.width);
        }
    }

    fn render_design(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let Some(form) = self.design.as_ref() else {
            return;
        };
        let text = Style::default().fg(theme.text_primary);
        let bold = text.add_modifier(Modifier::BOLD);
        let dim = Style::default().fg(theme.gray);
        let mut y = area.y;
        let end = area.y + area.height;
        let line = |buf: &mut Buffer, y: &mut u16, content: &str, style: Style| {
            if *y < end {
                put(buf, area.x, *y, area.width, content, style);
                *y += 1;
            }
        };
        let source = form
            .source
            .as_ref()
            .map(|entry| entry.path.display().to_string());
        line(
            buf,
            &mut y,
            &format!(
                "Draft a {} workflow for the agent. Nothing is sent: the draft opens in the composer for editing.",
                form.mode().label()
            ),
            dim,
        );
        if let Some(source) = source {
            line(buf, &mut y, &format!("Source: {source}"), dim);
        }
        y += 1;
        let name_style = if form.field == DesignField::Name {
            bold
        } else {
            text
        };
        let cursor = |active: bool| if active { "▏" } else { "" };
        let lock = if form.name_locked { " (kept)" } else { "" };
        line(
            buf,
            &mut y,
            &format!(
                "Name{lock}: {}{}",
                form.name,
                cursor(form.field == DesignField::Name && !form.name_locked)
            ),
            name_style,
        );
        y += 1;
        let intent_style = if form.field == DesignField::Intent {
            bold
        } else {
            text
        };
        line(buf, &mut y, "Intent (what should it do):", intent_style);
        let intent_lines: Vec<&str> = form.intent.split('\n').collect();
        let last = intent_lines.len().saturating_sub(1);
        for (index, intent_line) in intent_lines.iter().enumerate() {
            let tail = if index == last {
                cursor(form.field == DesignField::Intent)
            } else {
                ""
            };
            line(buf, &mut y, &format!("  {intent_line}{tail}"), text);
        }
        if let Some(error) = form.error.as_deref() {
            y += 1;
            line(buf, &mut y, error, Style::default().fg(theme.accent_error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Sandbox {
        root: PathBuf,
    }

    impl Sandbox {
        fn new(names: &[&str]) -> Self {
            let root = std::env::temp_dir().join(format!(
                "grok-workbench-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::SeqCst)
            ));
            let dir = root.join("proj").join(".pi").join("workflows");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::create_dir_all(root.join("home")).unwrap();
            for name in names {
                std::fs::write(
                    dir.join(format!("{name}.workflow.ts")),
                    format!(
                        "// {name} does a thing\nexport default defineWorkflow({{ name: \"{name}\", startAt: \"a\", nodes: {{ a: agent({{ agent: \"x\" }}) }}, edges: [] }});\n"
                    ),
                )
                .unwrap();
            }
            Self { root }
        }

        fn open(&self) -> WorkbenchState {
            WorkbenchState::open_with(self.root.join("proj"), self.root.join("home"), None)
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn press(state: &mut WorkbenchState, code: KeyCode) -> WorkbenchOutcome {
        state.handle_key(&KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn type_text(state: &mut WorkbenchState, text: &str) {
        for ch in text.chars() {
            press(state, KeyCode::Char(ch));
        }
    }

    #[test]
    fn library_lists_discovered_workflows_and_enter_previews() {
        let sandbox = Sandbox::new(&["alpha", "beta"]);
        let mut state = sandbox.open();
        assert_eq!(state.library.visible_len(), 2);
        press(&mut state, KeyCode::Char('j'));
        assert_eq!(state.library.selected_entry().unwrap().name, "beta");
        assert_eq!(press(&mut state, KeyCode::Enter), Out::Changed);
        assert_eq!(
            state.route(),
            Route::Preview {
                workflow: "beta".into()
            }
        );
    }

    #[test]
    fn esc_walks_back_through_the_stack_then_closes() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::Enter);
        assert!(matches!(state.route(), Route::Configure { .. }));
        press(&mut state, KeyCode::Esc);
        assert!(matches!(state.route(), Route::Preview { .. }));
        press(&mut state, KeyCode::Esc);
        assert_eq!(state.route(), Route::Library);
        assert_eq!(press(&mut state, KeyCode::Esc), Out::Close);
    }

    #[test]
    fn launch_needs_the_review_enter_and_follows_the_run() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Enter);
        // Opening Configure launches nothing.
        assert_eq!(press(&mut state, KeyCode::Enter), Out::Changed);
        let outcome = press(&mut state, KeyCode::Enter);
        match outcome {
            Out::Launch {
                flow_file,
                input_json,
            } => {
                assert!(flow_file.ends_with("alpha.workflow.ts"));
                assert_eq!(input_json, None);
            }
            other => panic!("expected launch, got {other:?}"),
        }
        assert_eq!(
            state.route(),
            Route::LiveRun {
                run_id: PENDING_RUN.into()
            }
        );
        // Esc from the live view returns to the preview and does not launch or cancel anything.
        assert_eq!(press(&mut state, KeyCode::Esc), Out::Changed);
        assert!(matches!(state.route(), Route::Preview { .. }));
    }

    #[test]
    fn json_input_is_reviewed_then_passed_unchanged() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::Char('e'));
        // The editor opens on `{}`; clear it before pasting.
        state.handle_key(&KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(state.handle_paste("{\"task\": \"x\"}"), Out::Changed);
        state.handle_key(&KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        match press(&mut state, KeyCode::Enter) {
            Out::Launch { input_json, .. } => {
                assert_eq!(input_json.as_deref(), Some("{\"task\":\"x\"}"));
            }
            other => panic!("expected launch, got {other:?}"),
        }
    }

    #[test]
    fn cancelled_config_keeps_its_input_for_the_next_open() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::Char('e'));
        state.handle_key(&KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        state.handle_paste("{\"a\": 1}");
        state.handle_key(&KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        press(&mut state, KeyCode::Esc);
        press(&mut state, KeyCode::Enter);
        assert_eq!(
            state.config.as_ref().unwrap().input().get("a"),
            Some(&Value::from(1))
        );
    }

    #[test]
    fn search_typing_does_not_trigger_shortcuts() {
        let sandbox = Sandbox::new(&["new-thing", "other"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('/'));
        type_text(&mut state, "new");
        // `n`, `e` and `w` filtered instead of opening a design form.
        assert!(state.design.is_none());
        assert_eq!(state.library.query(), "new");
        assert_eq!(state.library.visible_len(), 1);
        press(&mut state, KeyCode::Esc);
        assert_eq!(state.library.query(), "");
        assert_eq!(state.library.visible_len(), 2);
        // Esc cleared the search; it did not leave the library.
        assert_eq!(state.route(), Route::Library);
    }

    #[test]
    fn design_builds_an_editable_draft_and_never_sends() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('n'));
        type_text(&mut state, "my-flow");
        press(&mut state, KeyCode::Enter);
        type_text(&mut state, "summarize PRs");
        match press(&mut state, KeyCode::Enter) {
            Out::Draft(text) => {
                assert!(text.contains("my-flow"));
                assert!(text.contains("summarize PRs"));
                assert!(text.contains("Do not create, edit or delete any file until I approve"));
            }
            other => panic!("expected draft, got {other:?}"),
        }
    }

    #[test]
    fn design_rejects_an_existing_name_and_empty_intent() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('n'));
        type_text(&mut state, "alpha");
        press(&mut state, KeyCode::Enter);
        type_text(&mut state, "x");
        assert_eq!(press(&mut state, KeyCode::Enter), Out::Changed);
        assert!(state.design.as_ref().unwrap().error.is_some());
    }

    #[test]
    fn edit_keeps_the_name_and_asks_for_intent_only() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('e'));
        let form = state.design.as_ref().unwrap();
        assert_eq!(form.mode(), DesignMode::Revise);
        assert_eq!(form.field, DesignField::Intent);
        type_text(&mut state, "add a gate");
        match press(&mut state, KeyCode::Enter) {
            Out::Draft(text) => assert!(text.starts_with("Revise the PI workflow `alpha`")),
            other => panic!("expected draft, got {other:?}"),
        }
    }

    #[test]
    fn preview_includes_local_definition_but_does_not_follow_out_of_project() {
        let root = tempfile::tempdir().unwrap();
        let cwd = root.path().join("project");
        std::fs::create_dir(&cwd).unwrap();
        let main = cwd.join("alias.workflow.ts");
        let target = cwd.join("task.workflow.ts");
        std::fs::write(&target, "const inside = true;").unwrap();
        std::fs::write(&main, r#"export { default } from "./task.workflow.ts";"#).unwrap();
        assert!(preview_source(&cwd, &main).unwrap().contains("inside"));
        std::fs::write(
            root.path().join("other.workflow.ts"),
            "const outside = true;",
        )
        .unwrap();
        std::fs::write(&main, r#"export { default } from "../other.workflow.ts";"#).unwrap();
        assert!(!preview_source(&cwd, &main).unwrap().contains("outside"));
    }

    #[test]
    fn failed_launch_returns_to_preview_with_a_notice() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::Enter);
        state.accept_launch(Err("PIW unavailable".to_string()));
        assert!(!state.awaiting);
        assert_eq!(state.notice.as_deref(), Some("PIW unavailable"));
        assert!(matches!(state.route(), Route::Preview { .. }));
        assert!(state.notice.is_some());
    }

    #[test]
    fn f4_opens_the_inspector_and_esc_returns_to_the_same_place() {
        let sandbox = Sandbox::new(&["alpha", "beta"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('j'));
        press(&mut state, KeyCode::F(4));
        assert!(state.inspector.is_some());
        press(&mut state, KeyCode::Esc);
        assert!(state.inspector.is_none());
        assert_eq!(state.route(), Route::Library);
        assert_eq!(state.library.selected_entry().unwrap().name, "beta");
    }

    #[test]
    fn rendering_every_screen_fits_a_small_buffer() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        render_workbench_modal(&mut buf, area, &mut state, false);
        press(&mut state, KeyCode::Enter);
        render_workbench_modal(&mut buf, area, &mut state, false);
        press(&mut state, KeyCode::Enter);
        render_workbench_modal(&mut buf, area, &mut state, false);
        press(&mut state, KeyCode::Enter);
        render_workbench_modal(&mut buf, area, &mut state, false);
        press(&mut state, KeyCode::Esc);
        press(&mut state, KeyCode::Char('d'));
        render_workbench_modal(&mut buf, area, &mut state, false);
    }
}
