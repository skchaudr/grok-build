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
use crate::views::action_menu::{ActionMenu, MenuItem, MenuOutcome};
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
use crate::views::workflow_bench::{BenchOutcome, BenchState};
use crate::views::workflow_check::{self, Save, SaveOutcome};
use crate::views::workflow_live;
use crate::views::workflow_source;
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

/// A workflow open on the bench. A new one stays off disk until its first step is saved.
struct Bench {
    state: BenchState,
    path: PathBuf,
    /// What the file holds now; put back into the bench when a save cannot be written.
    on_disk: String,
    saving: Option<Save>,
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
    /// Where the workflow server's runs are mirrored.
    runs_mirror: Option<PathBuf>,
    /// One-second ticks since Home last read the runs.
    ticks: u32,
    nav: Navigation,
    library: WorkflowLibrary,
    home: PathBuf,
    searching: bool,
    library_scroll: usize,
    preview: Option<PreviewState>,
    config: Option<WorkflowConfigEditor>,
    config_entry: Option<Entry>,
    bench: Option<Bench>,
    /// Last reviewed input per workflow, so backing out of Configure keeps it.
    saved_inputs: HashMap<String, Value>,
    live: Option<LiveView>,
    design: Option<DesignForm>,
    inspector: Option<Box<AcpxModalState>>,
    launch: Option<WorkbenchLaunch>,
    awaiting: bool,
    notice: Option<String>,
    /// The `g` menu over the current screen.
    menu: Option<ActionMenu>,
    /// The chat behind is empty, so the list is the home screen: Esc stays on it.
    is_home: bool,
}

/// Home rereads the last results every this many one-second ticks.
const HOME_REFRESH_TICKS: u32 = 5;

impl WorkbenchState {
    /// Open on the library, discovering workflows under `cwd` and the home directory.
    pub fn open(cwd: PathBuf) -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut state = Self::open_with(cwd, home, bundle::runs_base());
        state.runs_mirror = crate::piw::runtime::mirror_root();
        state.refresh_library();
        state
    }

    pub fn open_with(cwd: PathBuf, home: PathBuf, runs_base: Option<PathBuf>) -> Self {
        let mut entries = workflow_library::discover(&cwd, &home);
        workflow_library::fill_last_results(&mut entries, runs_base.as_deref(), None);
        let library = WorkflowLibrary::new(entries);
        let mut nav = Navigation::new();
        nav.push(Location::new(Route::Library));
        Self {
            window: ModalWindowState::new(),
            cwd,
            runs_base,
            runs_mirror: None,
            ticks: 0,
            nav,
            library,
            home,
            searching: false,
            library_scroll: 0,
            preview: None,
            config: None,
            config_entry: None,
            bench: None,
            saved_inputs: HashMap::new(),
            live: None,
            design: None,
            inspector: None,
            launch: None,
            awaiting: false,
            notice: None,
            menu: None,
            is_home: false,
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
        if self.inspector.is_none() && self.route() == Route::Library {
            self.ticks += 1;
            if self.ticks >= HOME_REFRESH_TICKS {
                self.ticks = 0;
                let before = self.library.entries().to_vec();
                self.refresh_library();
                changed |= self.library.entries() != before.as_slice();
            }
        }
        if let Some(inspector) = self.inspector.as_mut() {
            changed |= inspector.poll();
        }
        if let Some(bench) = self.bench.as_mut()
            && let Some(outcome) = bench.saving.as_mut().and_then(Save::poll)
        {
            bench.saving = None;
            bench.state.set_notice(Some(match outcome {
                SaveOutcome::Checked { steps, problems } => match problems.first() {
                    Some(problem) => problem.clone(),
                    None => format!("checked: {steps} steps"),
                },
                SaveOutcome::Unavailable(reason) => format!("saved; not checked: {reason}"),
            }));
            changed = true;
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
            Route::Bench { .. } => match self.bench.as_mut() {
                Some(bench) => {
                    let outcome = bench.state.handle_paste(text);
                    self.bench_outcome(outcome)
                }
                None => Out::Unchanged,
            },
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
        if let Some(menu) = self.menu.as_mut() {
            return match menu.handle_key(key) {
                MenuOutcome::Unchanged => Out::Unchanged,
                MenuOutcome::Changed => Out::Changed,
                MenuOutcome::Close => {
                    self.menu = None;
                    Out::Changed
                }
                MenuOutcome::Choose { keys, stay } => self.run_menu_choice(&keys, stay),
            };
        }
        if is_plain(key)
            && matches!(key.code, KeyCode::Char('g' | '?'))
            && let Some(items) = self.menu_items()
        {
            self.menu = Some(ActionMenu::new("Menu", items));
            return Out::Changed;
        }
        match self.route() {
            Route::Library => self.library_key(key),
            Route::Preview { .. } => self.preview_key(key),
            Route::Configure { .. } => self.config_key(key),
            Route::Bench { .. } => self.bench_key(key),
            Route::LiveRun { .. } => self.live_key(key),
            Route::Agent { .. } | Route::Inspector { .. } => self.back(),
        }
    }

    /// Hand the screen the keys of the chosen menu row; a setting leaves the menu open.
    fn run_menu_choice(&mut self, keys: &[KeyEvent], stay: bool) -> WorkbenchOutcome {
        let menu = self.menu.take();
        let mut outcome = Out::Changed;
        for key in keys {
            outcome = self.dispatch_key(key);
        }
        if stay && let (Some(mut menu), Some(items)) = (menu, self.menu_items()) {
            menu.set_items(items);
            self.menu = Some(menu);
        }
        match outcome {
            Out::Unchanged => Out::Changed,
            other => other,
        }
    }

    /// Every action of the current screen; None where typed letters are text.
    fn menu_items(&self) -> Option<Vec<MenuItem>> {
        let ch = KeyCode::Char;
        let top = || MenuItem::action("Top", KeyCode::Home);
        let bottom = || MenuItem::action("Bottom", ch('G'));
        Some(match self.route() {
            Route::Library if self.searching => return None,
            Route::Library => {
                let mut items = Vec::new();
                let selected = self.library.selected_entry().is_some();
                if selected {
                    items.push(MenuItem::action("Open", KeyCode::Enter));
                }
                items.push(MenuItem::action("New workflow", ch('n')));
                items.push(MenuItem::action("Design one with an agent", ch('N')));
                if selected {
                    items.push(MenuItem::action("Revise with an agent", ch('e')));
                    items.push(MenuItem::action("Duplicate", ch('d')));
                    items.push(MenuItem::action("Preview", ch('p')));
                }
                items.push(MenuItem::action("Filter the list", ch('/')));
                items.push(MenuItem::action("Latest run", ch('l')));
                items.push(MenuItem::action("All runs", KeyCode::F(4)));
                items.push(MenuItem::action("Refresh the list", ch('r')));
                items.push(MenuItem::action("Go to the chat (F5 returns)", ch('t')));
                items.push(top());
                items.push(bottom());
                items
            }
            Route::Preview { .. } => vec![
                MenuItem::action("Review inputs and run", KeyCode::Enter),
                MenuItem::action("Revise with an agent", ch('e')),
                MenuItem::action("Duplicate", ch('d')),
                MenuItem::action("All runs", KeyCode::F(4)),
                top(),
            ],
            Route::Bench { .. } => return self.bench.as_ref()?.state.menu_items(),
            Route::LiveRun { .. } => {
                let live = self.live.as_ref()?;
                vec![
                    MenuItem::action("Open in the run view", ch('i')),
                    MenuItem::toggle("Follow the newest step", ch('f'), live.follow),
                    MenuItem::action("Answer a waiting question", ch('d')),
                    MenuItem::action("Replay this step", ch('r')),
                    MenuItem::action("Ask an agent about it", ch('a')),
                    top(),
                    bottom(),
                ]
            }
            Route::Configure { .. } | Route::Agent { .. } | Route::Inspector { .. } => return None,
        })
    }

    /// Esc: pop the return stack. An empty stack closes the workbench.
    fn back(&mut self) -> WorkbenchOutcome {
        if matches!(self.route(), Route::LiveRun { .. }) {
            self.awaiting = false;
            self.launch = None;
            self.live = None;
        }
        if matches!(self.route(), Route::Bench { .. }) {
            self.bench = None;
            self.refresh_library();
        }
        match self.nav.back() {
            Some(_) => Out::Changed,
            None if self.is_home => Out::Unchanged,
            None => Out::Close,
        }
    }

    /// Make the list the home screen; `t` is then the way to the chat.
    pub fn set_home(&mut self, is_home: bool) {
        self.is_home = is_home;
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
            KeyCode::Enter => self.open_bench(),
            KeyCode::Char('n') if plain => self.open_new_bench(),
            KeyCode::Char('p') if plain => self.open_preview(),
            KeyCode::Char('N') => self.open_design(None, DesignMode::New),
            KeyCode::Char('e') if plain => {
                let entry = self.library.selected_entry().cloned();
                self.open_design(entry, DesignMode::Revise)
            }
            KeyCode::Char('d') if plain => {
                let entry = self.library.selected_entry().cloned();
                self.open_design(entry, DesignMode::Duplicate)
            }
            KeyCode::Char('l') if plain => self.open_latest_run(),
            KeyCode::Char('t') if plain => Out::Close,
            KeyCode::Char('r') if plain => {
                self.refresh_library();
                self.notice = Some(format!("{} workflows", self.library.entries().len()));
                Out::Changed
            }
            KeyCode::F(4) => self.open_inspector(None),
            _ => Out::Unchanged,
        }
    }

    fn fill_results(&self, entries: &mut [Entry]) {
        workflow_library::fill_last_results(
            entries,
            self.runs_base.as_deref(),
            self.runs_mirror.as_deref(),
        );
    }

    /// Find the workflows again, with the result of each one's newest run.
    fn refresh_library(&mut self) {
        let mut entries = workflow_library::discover(&self.cwd, &self.home);
        self.fill_results(&mut entries);
        self.library.set_entries(entries);
    }

    fn open_bench(&mut self) -> WorkbenchOutcome {
        let Some(entry) = self.library.selected_entry().cloned() else {
            return Out::Unchanged;
        };
        match std::fs::read_to_string(&entry.path) {
            Ok(text) => {
                let state = BenchState::new(entry.name.clone(), text);
                self.push_bench(entry.name, entry.path, state, true)
            }
            Err(error) => {
                self.notice = Some(format!("cannot read {}: {error}", entry.path.display()));
                Out::Changed
            }
        }
    }

    /// An empty workflow; its file is written when its first step is saved.
    fn open_new_bench(&mut self) -> WorkbenchOutcome {
        let found = (1..100).find_map(|n| {
            let name = if n == 1 {
                "new-workflow".to_string()
            } else {
                format!("new-workflow-{n}")
            };
            workflow_check::new_workflow_path(&self.cwd, &name)
                .ok()
                .map(|path| (name, path))
        });
        let Some((name, path)) = found else {
            self.notice = Some("cannot find a free name for a new workflow".to_string());
            return Out::Changed;
        };
        let text = workflow_source::empty_workflow(&name);
        self.push_bench(name.clone(), path, BenchState::new(name, text), false)
    }

    fn push_bench(
        &mut self,
        name: String,
        path: PathBuf,
        state: BenchState,
        exists: bool,
    ) -> WorkbenchOutcome {
        let on_disk = if exists { state.source().to_string() } else { String::new() };
        self.bench = Some(Bench {
            state,
            path,
            on_disk,
            saving: None,
        });
        self.nav.push(Location::new(Route::Bench { workflow: name }));
        Out::Changed
    }

    fn bench_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        let Some(bench) = self.bench.as_mut() else {
            return self.back();
        };
        if key.code == KeyCode::F(4) {
            return self.open_inspector(None);
        }
        let outcome = bench.state.handle_key(key);
        self.bench_outcome(outcome)
    }

    fn bench_outcome(&mut self, outcome: BenchOutcome) -> WorkbenchOutcome {
        match outcome {
            BenchOutcome::Unchanged => Out::Unchanged,
            BenchOutcome::Changed => Out::Changed,
            BenchOutcome::Close => self.back(),
            BenchOutcome::Save(text) => {
                self.save_bench(text);
                Out::Changed
            }
            BenchOutcome::Run => self.run_from_bench(),
        }
    }

    /// Write the change into the workflow file; the check runs in the background.
    fn save_bench(&mut self, text: String) {
        let Some(bench) = self.bench.as_mut() else {
            return;
        };
        // A new workflow with no steps stays off disk.
        if bench.on_disk.is_empty() && workflow_source::read_steps(&text).is_ok_and(|s| s.is_empty())
        {
            return;
        }
        match Save::start(&bench.path, &text, &self.cwd) {
            Ok(save) => {
                bench.on_disk = text;
                bench.saving = Some(save);
            }
            Err(error) => {
                let source = if bench.on_disk.is_empty() {
                    workflow_source::empty_workflow(bench.state.name())
                } else {
                    bench.on_disk.clone()
                };
                bench.state.set_source(source);
                bench.state.set_notice(Some(error));
            }
        }
    }

    /// `r` on the bench: the preview's input review, then the launch path that exists today.
    fn run_from_bench(&mut self) -> WorkbenchOutcome {
        let Some(bench) = self.bench.as_ref() else {
            return Out::Unchanged;
        };
        if bench.on_disk.is_empty() {
            self.notice = Some("add a step before running".to_string());
            return Out::Changed;
        }
        let path = bench.path.clone();
        let name = bench.state.name().to_string();
        let source = preview_source(&self.cwd, &path);
        let entry = Entry {
            name,
            path,
            source: String::new(),
            last_status: None,
            last_started_ms: None,
        };
        self.preview = Some(PreviewState {
            entry,
            source,
            cache: None,
            scroll: 0,
        });
        self.open_config()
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
            Route::Bench { .. } => "Workflows".to_string(),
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
        if self.menu.is_some() {
            return vec!["\u{21B5} choose".to_string(), "Esc close".to_string()];
        }
        if self.design.is_none()
            && let (Route::Bench { .. }, Some(bench)) = (self.route(), self.bench.as_ref())
        {
            return bench.state.shortcut_labels();
        }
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
                Route::Library if self.is_home => {
                    &["↵ open", "n new", "/ filter", "g menu", "Ctrl+D twice: quit"]
                }
                Route::Library => &["↵ open", "n new", "/ filter", "g menu"],
                Route::Preview { .. } => &[
                    "Enter review inputs",
                    "Esc back",
                    "g menu",
                ],
                Route::Configure { .. } => &["Follow the input editor below"],
                Route::Bench { .. } => &["Esc back"],
                Route::LiveRun { .. } => &[
                    "j/k step",
                    "d decide",
                    "Esc back",
                    "g menu",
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
            Route::Bench { .. } => {
                if let Some(bench) = state.bench.as_mut() {
                    bench.state.render(buf, body, &theme);
                }
            }
            Route::LiveRun { .. } => state.render_live(buf, body, &theme),
            Route::Agent { .. } | Route::Inspector { .. } => {}
        }
    }
    if let Some(menu) = state.menu.as_ref() {
        menu.render(buf, body, &theme);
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

/// Colour of the result column on the Home list; never-run rows stay dim.
fn library_result_style(result: Option<workflow_library::LastResult>, theme: &Theme) -> Style {
    use workflow_library::LastResult;
    let color = match result {
        None => theme.gray,
        Some(LastResult::Passed) => theme.accent_success,
        Some(LastResult::Failed) => theme.accent_error,
        Some(LastResult::Stopped | LastResult::Waiting) => theme.warning,
        Some(LastResult::Running) => theme.accent_running,
    };
    Style::default().fg(color)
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
        let name_w = self
            .library
            .visible()
            .map(|entry| UnicodeWidthStr::width(entry.name.as_str()))
            .max()
            .unwrap_or(0)
            .clamp(12, 30)
            .min((area.width as usize).saturating_sub(4));
        // Columns: marker, name, result (9 wide), date.
        let result_offset = 3 + name_w + 2;
        let date_offset = result_offset + 9 + 2;
        for (index, entry) in self
            .library
            .visible()
            .enumerate()
            .skip(self.library_scroll)
            .take(rows)
        {
            let is_selected = selected == Some(index);
            let marker = if is_selected { "▸" } else { " " };
            let row = format!(" {marker} {:<name_w$}", truncate_str(&entry.name, name_w));
            let mut style = text;
            if is_selected {
                style = style.bg(theme.bg_highlight).add_modifier(Modifier::BOLD);
            }
            let row_y = y + (index - self.library_scroll) as u16;
            put_row(buf, area.x, row_y, area.width, &row, style);

            let mut result_style = library_result_style(entry.last_status, theme);
            let mut date_style = dim;
            if is_selected {
                result_style = result_style.bg(theme.bg_highlight);
                date_style = date_style.bg(theme.bg_highlight);
            }
            if result_offset < area.width as usize {
                put(
                    buf,
                    area.x + result_offset as u16,
                    row_y,
                    area.width - result_offset as u16,
                    entry.last_result_label(),
                    result_style,
                );
            }
            if let Some(started) = entry.last_started_ms
                && date_offset < area.width as usize
            {
                put(
                    buf,
                    area.x + date_offset as u16,
                    row_y,
                    area.width - date_offset as u16,
                    &workflow_library::short_date(started),
                    date_style,
                );
            }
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

    #[test]
    fn f4_opens_the_runs_from_the_bench_and_esc_returns_to_it() {
        let sb = Sandbox::new(&["ship"]);
        let mut state = sb.open();
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::F(4));
        assert!(state.inspector.is_some());
        press(&mut state, KeyCode::Esc);
        assert!(state.inspector.is_none());
        assert!(matches!(state.route(), Route::Bench { .. }));
    }

    #[test]
    fn home_shows_the_result_of_a_workflow_server_run() {
        let sb = Sandbox::new(&["ship"]);
        let run = sb.root.join("mirror").join("piw-1");
        std::fs::create_dir_all(&run).unwrap();
        let manifest = serde_json::json!({
            "schema": "acpx.flow-run-bundle.v1",
            "runId": "1",
            "flowName": "ship",
            "flowPath": sb.root.join("proj/.pi/workflows/ship.workflow.ts"),
            "startedAt": "2026-12-22T10:13:04.703Z",
            "status": "completed",
        });
        std::fs::write(run.join("manifest.json"), manifest.to_string()).unwrap();
        let mut state = sb.open();
        assert_eq!(state.library.entries()[0].last_status, None);
        state.runs_mirror = Some(sb.root.join("mirror"));
        let changed = (0..HOME_REFRESH_TICKS).fold(false, |c, _| state.poll() | c);
        assert!(changed, "Home rereads the runs by itself");
        assert_eq!(
            state.library.entries()[0].last_status,
            Some(workflow_library::LastResult::Passed)
        );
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
    fn home_enter_bench_popup_change_call_limit_is_saved_to_the_file() {
        let sandbox = Sandbox::new(&["alpha"]);
        let file = sandbox
            .root
            .join("proj/.pi/workflows/alpha.workflow.ts");
        let before = std::fs::read_to_string(&file).unwrap();
        assert!(!before.contains("maxToolCalls"));
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Enter);
        assert!(matches!(state.route(), Route::Bench { .. }));
        press(&mut state, KeyCode::Enter);
        for _ in 0..5 {
            press(&mut state, KeyCode::Down);
        }
        press(&mut state, KeyCode::Char(' '));
        let after = std::fs::read_to_string(&file).unwrap();
        assert!(after.contains("maxToolCalls: 5"), "{after}");
        // The popup shows the new value and Esc walks back to the Home list.
        let area = Rect::new(0, 0, 80, 24);
        let mut buf = Buffer::empty(area);
        render_workbench_modal(&mut buf, area, &mut state, false);
        press(&mut state, KeyCode::Esc);
        press(&mut state, KeyCode::Esc);
        assert_eq!(state.route(), Route::Library);
    }

    use crate::views::workflow_library::{
        Entry as HomeEntry, LastResult, RunRecord, apply_runs, short_date,
    };

    fn home_entry(name: &str, status: Option<LastResult>, started: Option<i64>) -> HomeEntry {
        HomeEntry {
            name: name.to_string(),
            path: PathBuf::from(format!("/nowhere/{name}.workflow.ts")),
            source: "project".to_string(),
            last_status: status,
            last_started_ms: started,
        }
    }

    fn run_record(name: &str, status: LastResult, started_ms: i64) -> RunRecord {
        RunRecord {
            flow_path: PathBuf::from(format!("/nowhere/{name}.workflow.ts")),
            status,
            started_ms,
        }
    }

    fn home_rows(state: &mut WorkbenchState, width: u16, height: u16) -> Vec<String> {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        let theme = Theme::current();
        state.render_library(&mut buf, area, &theme);
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| {
                        buf.content()[y as usize * width as usize + x as usize]
                            .symbol()
                            .to_string()
                    })
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    const DEC_10_NOON_MS: i64 = 1_796_904_000_000;

    #[test]
    fn last_result_takes_the_newest_run_for_the_entry_path() {
        let mut entries = vec![home_entry("alpha", None, None), home_entry("beta", None, None)];
        let runs = vec![
            run_record("alpha", LastResult::Failed, 300),
            run_record("alpha", LastResult::Passed, 100),
        ];
        apply_runs(&mut entries, &runs);
        assert_eq!(entries[0].last_status, Some(LastResult::Failed));
        assert_eq!(entries[0].last_started_ms, Some(300));
        assert_eq!(entries[0].last_result_label(), "failed");
        assert_eq!(entries[1].last_status, None);
        assert_eq!(entries[1].last_started_ms, None);
        assert_eq!(entries[1].last_result_label(), "never run");
    }

    #[test]
    fn last_result_is_cleared_when_no_run_matches() {
        let mut entries = vec![home_entry("alpha", Some(LastResult::Passed), Some(5))];
        apply_runs(&mut entries, &[run_record("other", LastResult::Passed, 9)]);
        assert_eq!(entries[0].last_status, None);
    }

    #[test]
    fn short_date_words_the_month_and_day() {
        assert_eq!(short_date(0), "Jan 1");
        assert_eq!(short_date(DEC_10_NOON_MS), "Dec 10");
    }

    fn screen(state: &mut WorkbenchState) -> String {
        let area = Rect::new(0, 0, 100, 30);
        let mut buf = Buffer::empty(area);
        render_workbench_modal(&mut buf, area, state, false);
        (0..area.height)
            .map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n")
            .collect()
    }

    #[test]
    fn g_menu_holds_every_home_action_and_runs_the_chosen_one() {
        let sandbox = Sandbox::new(&["alpha", "beta"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('g'));
        let text = screen(&mut state);
        for want in ["Open", "New workflow", "Revise with an agent", "Duplicate", "Preview", "All runs"] {
            assert!(text.contains(want), "missing {want}:\n{text}");
        }
        press(&mut state, KeyCode::Esc);
        assert!(state.menu.is_none());
        assert_eq!(state.route(), Route::Library, "Esc closes only the menu");

        press(&mut state, KeyCode::Char('g'));
        press(&mut state, KeyCode::Enter);
        assert!(state.menu.is_none());
        assert!(matches!(state.route(), Route::Bench { .. }));
        press(&mut state, KeyCode::Char('g'));
        assert!(screen(&mut state).contains("Add a step"));
    }

    #[test]
    fn gg_still_goes_to_the_top_of_home() {
        let sandbox = Sandbox::new(&["alpha", "beta"]);
        let mut state = sandbox.open();
        let first = state.library.selected_entry().map(|e| e.name.clone());
        press(&mut state, KeyCode::Char('G'));
        assert_ne!(state.library.selected_entry().map(|e| e.name.clone()), first);
        press(&mut state, KeyCode::Char('g'));
        press(&mut state, KeyCode::Char('g'));
        assert_eq!(state.library.selected_entry().map(|e| e.name.clone()), first);
        assert!(state.menu.is_none());
    }

    #[test]
    fn home_footer_reads_open_new_filter_menu() {
        let sandbox = Sandbox::new(&["alpha"]);
        let state = sandbox.open();
        assert_eq!(
            state.shortcut_labels(),
            vec!["↵ open", "n new", "/ filter", "g menu"]
        );
    }

    #[test]
    fn home_list_renders_empty() {
        let sandbox = Sandbox::new(&[]);
        let mut state = sandbox.open();
        let rows = home_rows(&mut state, 60, 10);
        assert!(rows.iter().all(|row| !row.contains('▸')));
        assert!(rows.iter().all(|row| !row.contains("never run")));
    }

    #[test]
    fn home_list_renders_one_row_per_workflow_with_last_result() {
        let sandbox = Sandbox::new(&[]);
        let mut state = sandbox.open();
        state.library.set_entries(vec![
            home_entry("alpha", None, None),
            home_entry("beta", Some(LastResult::Passed), Some(DEC_10_NOON_MS)),
        ]);
        let rows = home_rows(&mut state, 60, 10);
        assert_eq!(rows[0], "");
        assert_eq!(rows[1], format!(" ▸ {:<12}  never run", "alpha"));
        assert_eq!(
            rows[2],
            format!("   {:<12}  {:<9}  Dec 10", "beta", "passed")
        );
        assert_eq!(rows[3], "");
    }

    #[test]
    fn home_list_renders_filtered() {
        let sandbox = Sandbox::new(&[]);
        let mut state = sandbox.open();
        state.library.set_entries(vec![
            home_entry("alpha", None, None),
            home_entry("beta", Some(LastResult::Passed), Some(DEC_10_NOON_MS)),
        ]);
        state.library.set_query("bet".to_string());
        let rows = home_rows(&mut state, 60, 10);
        assert_eq!(rows[0], "/ bet");
        assert!(rows[2].starts_with(" ▸ beta"));
        assert!(rows.iter().all(|row| !row.contains("alpha")));
    }

    #[test]
    fn home_list_renders_at_narrow_width() {
        let sandbox = Sandbox::new(&[]);
        let mut state = sandbox.open();
        state.library.set_entries(vec![home_entry(
            "message-viewer-return",
            Some(LastResult::Failed),
            Some(DEC_10_NOON_MS),
        )]);
        let rows = home_rows(&mut state, 20, 8);
        assert!(rows[1].starts_with(" ▸ "));
        assert!(rows.iter().all(|row| row.chars().count() <= 20));
    }

    #[test]
    fn library_lists_discovered_workflows_and_enter_previews() {
        let sandbox = Sandbox::new(&["alpha", "beta"]);
        let mut state = sandbox.open();
        assert_eq!(state.library.visible_len(), 2);
        press(&mut state, KeyCode::Char('j'));
        assert_eq!(state.library.selected_entry().unwrap().name, "beta");
        assert_eq!(press(&mut state, KeyCode::Char('p')), Out::Changed);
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
        press(&mut state, KeyCode::Char('p'));
        press(&mut state, KeyCode::Enter);
        assert!(matches!(state.route(), Route::Configure { .. }));
        press(&mut state, KeyCode::Esc);
        assert!(matches!(state.route(), Route::Preview { .. }));
        press(&mut state, KeyCode::Esc);
        assert_eq!(state.route(), Route::Library);
        assert_eq!(press(&mut state, KeyCode::Esc), Out::Close);
    }

    #[test]
    fn esc_stays_on_the_list_when_it_is_the_home_screen() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        state.set_home(true);
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::Esc);
        assert_eq!(state.route(), Route::Library);
        assert_eq!(press(&mut state, KeyCode::Esc), Out::Unchanged);
        assert_eq!(press(&mut state, KeyCode::Esc), Out::Unchanged);
        assert_eq!(state.route(), Route::Library);
        press(&mut state, KeyCode::Char('g'));
        assert_eq!(press(&mut state, KeyCode::Char('t')), Out::Close);
    }

    #[test]
    fn launch_needs_the_review_enter_and_follows_the_run() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('p'));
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
        press(&mut state, KeyCode::Char('p'));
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
        press(&mut state, KeyCode::Char('p'));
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
        press(&mut state, KeyCode::Char('N'));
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
        press(&mut state, KeyCode::Char('N'));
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
        press(&mut state, KeyCode::Char('p'));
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
