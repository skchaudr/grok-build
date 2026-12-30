//! Workflows workbench: one overlay that ties the workflow_* modules together.
//!
//! Library -> Bench -> Configure (a run's inputs) -> Live Run, with Design drafts and the F4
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
use crate::views::workflow_bench::{BenchOutcome, BenchState, RunLine};
use crate::views::workflow_check::{self, Check, CheckReport, CheckState, Save, SaveOutcome};
use crate::views::workflow_source;
use crate::views::workflow_navigation::{Location, Navigation, Route};

pub use crate::views::panels;
use panels::{PanelSpec, Panels, PanelsKey};
use std::time::{SystemTime, UNIX_EPOCH};

const PANEL_LIVE: usize = 0;
const PANEL_STEPS: usize = 1;
const PANEL_RUNS: usize = 2;
const PANEL_LIBRARY: usize = 3;
const PANEL_MODELS: usize = 4;
const PANEL_CHECK: usize = 5;

/// Home's panels (docs/hub-panels.md).
/// Default home view is a clean 2-panel layout: `1 Current run` (hero run + inline steps)
/// beside `4 Workflows` (deduplicated runnable library). Extra panels remain toggleable via `c` or 2/3/5/6.
static HOME_PANELS: [PanelSpec; 6] = [
    PanelSpec { key: '1', id: "live", label: "Current run", starts_on: true },
    PanelSpec { key: '2', id: "steps", label: "Steps", starts_on: false },
    PanelSpec { key: '3', id: "runs", label: "Past runs", starts_on: false },
    PanelSpec { key: '4', id: "library", label: "Workflows", starts_on: true },
    PanelSpec { key: '5', id: "models", label: "Models + harnesses", starts_on: false },
    PanelSpec { key: '6', id: "check", label: "Workflow check", starts_on: false },
];

/// The panels that take the focus: Tab moves between them, the arrows move in the one in focus
/// (its row, or its first line for the models and the check), and Enter opens what it is about.
const LIST_PANELS: [usize; 5] =
    [PANEL_LIVE, PANEL_RUNS, PANEL_LIBRARY, PANEL_MODELS, PANEL_CHECK];
/// Narrower than this, the check panel puts each heading above its text.
const CHECK_STACK_BELOW: usize = 44;
/// When the check does not fit its panel, a list of steps keeps this many names and a count.
const CHECK_NAMES: usize = 4;
/// When the check does not fit its panel, a topic keeps this many lines and a count.
const CHECK_FACTS: usize = 2;
const CHECK_HEAD_W: usize = 17;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepMark {
    Pending,
    Running,
    Waiting,
    Done,
    Failed,
    Other,
}

/// One step of the live or latest run, for the steps panel and the models panel.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StepRow {
    id: String,
    mark: StepMark,
    /// The state in a word; empty for a step not reached.
    word: String,
    harness: Option<String>,
    model: Option<String>,
}

#[derive(Clone, Copy)]
enum Move {
    By(isize),
    First,
    Last,
}

impl Move {
    fn apply(self, at: usize, len: usize) -> usize {
        let Some(last) = len.checked_sub(1) else {
            return 0;
        };
        match self {
            Move::By(delta) => (at as isize).saturating_add(delta).clamp(0, last as isize) as usize,
            Move::First => 0,
            Move::Last => last,
        }
    }

    /// The first row of a scrolled panel after this move. The panel pulls it back to its last
    /// full page when it draws.
    fn scroll(self, at: usize) -> usize {
        match self {
            Move::By(delta) => at.saturating_add_signed(delta),
            Move::First => 0,
            Move::Last => usize::MAX,
        }
    }
}

/// What Home's panels show. Read on open, on `r` and on the poll, never per frame.
#[derive(Default)]
struct Hub {
    /// Every run, acpx and workflow server, newest first.
    runs: Vec<bundle::RunSummary>,
    /// Rows of the live panel, as indices into `runs`: the running ones, else the newest.
    live: Vec<usize>,
    live_selected: usize,
    runs_selected: usize,
    runs_scroll: usize,
    /// The first row of the models panel once it has been scrolled; None follows the run.
    models_scroll: Option<usize>,
    /// The first row the models panel drew last.
    models_first: usize,
    /// The first row of the check panel.
    check_scroll: usize,
    /// The run the steps and models panels are about.
    subject: Option<Run>,
    subject_name: String,
    steps: Vec<StepRow>,
    /// The last check of each workflow file, with the file's change time when it ran.
    checks: HashMap<PathBuf, (Option<SystemTime>, CheckState)>,
    checking: Option<(PathBuf, Option<SystemTime>, Check)>,
    /// Off in tests, which must not start pi-workflows.
    live_checks: bool,
    /// The workflow asked about before its file is deleted: the file and its name.
    delete: Option<(PathBuf, String)>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// Still going: running and written lately, or waiting on an answer for less than a day.
fn is_live(run: &bundle::RunSummary, now_ms: i64) -> bool {
    match run.status {
        bundle::RunStatus::Running => !bundle::is_stalled(run, now_ms),
        bundle::RunStatus::Waiting => !bundle::is_old_wait(run, now_ms),
        _ => false,
    }
}

fn run_name(run: &bundle::RunSummary) -> &str {
    if run.flow_name.is_empty() { &run.run_id } else { &run.flow_name }
}

/// The folder a workflow file is checked in: its repository, else `fallback`.
fn workflow_cwd(path: &Path, fallback: &Path) -> PathBuf {
    let workflows = path.parent();
    let pi = workflows.and_then(Path::parent);
    match (
        workflows.and_then(Path::file_name),
        pi.and_then(Path::file_name),
        pi.and_then(Path::parent),
    ) {
        (Some(w), Some(p), Some(repo)) if w == "workflows" && p == ".pi" => repo.to_path_buf(),
        _ => fallback.to_path_buf(),
    }
}

/// A step's mark from the name of its outcome.
fn outcome_mark(debug: &str) -> (StepMark, String) {
    let word = debug
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    let has = |parts: &[&str]| parts.iter().any(|part| word.contains(part));
    let mark = if has(&["fail", "error", "timed", "timeout", "cancel"]) {
        StepMark::Failed
    } else if has(&["ok", "success", "complete", "pass", "done"]) {
        StepMark::Done
    } else if has(&["run", "progress", "start"]) {
        StepMark::Running
    } else {
        StepMark::Other
    };
    (mark, word)
}

/// One row per step of the flow, with what it ran with (else what the flow asked for).
/// Reads the run folder.
fn step_rows(run: &Run) -> Vec<StepRow> {
    let ran_with = bundle::step_settings(&run.summary.dir);
    let asked_for = bundle::node_settings(&run.summary.dir);
    let mut ids: Vec<String> = run.flow.nodes.iter().map(|node| node.id.clone()).collect();
    for step in &run.steps {
        if !ids.contains(&step.node_id) {
            ids.push(step.node_id.clone());
        }
    }
    let summary = &run.summary;
    ids.into_iter()
        .map(|id| {
            let last = run.steps.iter().rev().find(|step| step.node_id == id);
            let ran = last.and_then(|step| ran_with.get(&step.attempt_id));
            let asked = asked_for.get(&id);
            let harness = ran
                .and_then(|settings| settings.agent.clone())
                .or_else(|| asked.and_then(|settings| settings.agent.clone()))
                .or_else(|| last.and_then(|step| step.agent_name.clone()));
            let model = ran
                .and_then(|settings| settings.model.clone())
                .or_else(|| asked.and_then(|settings| settings.model.clone()));
            let here = summary.current_node.as_deref() == Some(id.as_str());
            let waited = summary.waiting_on.as_deref() == Some(id.as_str());
            let (mark, word) = if here && summary.status == bundle::RunStatus::Running {
                (StepMark::Running, "running".to_string())
            } else if summary.status == bundle::RunStatus::Waiting && (here || waited) {
                (StepMark::Waiting, "waiting".to_string())
            } else {
                match last {
                    Some(step) => outcome_mark(&format!("{:?}", step.outcome)),
                    None => (StepMark::Pending, String::new()),
                }
            };
            StepRow { id, mark, word, harness, model }
        })
        .collect()
}

fn put_at(buf: &mut Buffer, area: Rect, y: u16, offset: usize, text: &str, style: Style) {
    if offset < area.width as usize {
        put(buf, area.x + offset as u16, y, area.width - offset as u16, text, style);
    }
}

fn column_width<'a>(texts: impl Iterator<Item = &'a str>, least: usize, most: usize) -> usize {
    texts.map(UnicodeWidthStr::width).max().unwrap_or(0).clamp(least, most)
}

struct RowLook {
    selected: bool,
    focused: bool,
    name_w: usize,
}

/// One run on one line: name, result, date, and `extra` when there is room.
fn run_row(
    buf: &mut Buffer,
    area: Rect,
    y: u16,
    run: &bundle::RunSummary,
    extra: &str,
    look: RowLook,
    theme: &Theme,
) {
    let result = workflow_library::LastResult::of(&run.status);
    let marker = if look.selected && look.focused { "▸" } else { " " };
    let mut style = Style::default().fg(theme.text_primary);
    let mut result_style = library_result_style(result, theme);
    let mut dim = Style::default().fg(theme.gray);
    if look.selected && look.focused {
        style = style.bg(theme.bg_highlight).add_modifier(Modifier::BOLD);
        result_style = result_style.bg(theme.bg_highlight);
        dim = dim.bg(theme.bg_highlight);
    }
    let name_w = look.name_w;
    let row = format!("{marker} {:<name_w$}", truncate_str(run_name(run), name_w));
    put_row(buf, area.x, y, area.width, &row, style);
    let result_at = 2 + name_w + 2;
    let label = result.map_or("unknown", workflow_library::LastResult::label);
    put_at(buf, area, y, result_at, label, result_style);
    put_at(buf, area, y, result_at + 11, &workflow_library::short_date(run.started_ms), dim);
    put_at(buf, area, y, result_at + 19, extra, dim);
}

/// The check panel's lines: heading, text, colour of the text. The answers come first and the
/// check's warnings last; a topic the report does not cover has no line.
fn check_lines(report: &CheckReport, theme: &Theme) -> Vec<(&'static str, String, Style)> {
    let text = Style::default().fg(theme.text_primary);
    let warning = Style::default().fg(theme.warning);
    let mut lines = vec![("Steps", report.steps.to_string(), text)];
    for topic in workflow_check::Topic::ALL {
        let facts = report.facts.iter().filter(|(of, _)| *of == topic);
        for (index, (_, fact)) in facts.enumerate() {
            lines.push((if index == 0 { topic.heading() } else { "" }, fact.clone(), text));
        }
    }
    for (index, problem) in report.problems.iter().enumerate() {
        lines.push((if index == 0 { "Problems" } else { "" }, problem.clone(), warning));
    }
    lines
}

/// A list of names after a colon, cut to its first few and a count of the rest.
fn short_names(fact: &str) -> String {
    let Some((head, names)) = fact.split_once(": ") else {
        return fact.to_string();
    };
    let names: Vec<&str> = names.split(", ").collect();
    if names.len() <= CHECK_NAMES + 1 {
        return fact.to_string();
    }
    format!(
        "{head}: {} and {} more",
        names[..CHECK_NAMES].join(", "),
        names.len() - CHECK_NAMES
    )
}

/// The check's lines for a panel too short for all of them: a long list of steps becomes its
/// first names and a count, and a topic with many lines keeps its first ones and a count.
fn short_check(
    lines: Vec<(&'static str, String, Style)>,
    dim: Style,
) -> Vec<(&'static str, String, Style)> {
    let listed = [
        workflow_check::Topic::Changes.heading(),
        workflow_check::Topic::Retries.heading(),
        workflow_check::Topic::StepError.heading(),
    ];
    let mut out = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let end = (at + 1..lines.len())
            .find(|&next| !lines[next].0.is_empty())
            .unwrap_or(lines.len());
        let group = &lines[at..end];
        let names = listed.contains(&group[0].0);
        let keep = if group.len() > CHECK_FACTS + 1 { CHECK_FACTS } else { group.len() };
        for (head, fact, style) in &group[..keep] {
            let fact = if names { short_names(fact) } else { fact.clone() };
            out.push((*head, fact, *style));
        }
        if keep < group.len() {
            out.push(("", format!("and {} more", group.len() - keep), dim));
        }
        at = end;
    }
    out
}

/// The check's rows for a narrow panel: a heading alone on its row with its text under it,
/// wrapped at words. A short answer stays beside its heading.
fn stacked_check(
    lines: Vec<(&'static str, String, Style)>,
    width: usize,
) -> Vec<(&'static str, String, Style)> {
    let room = width.saturating_sub(2).max(1);
    let mut rows = Vec::new();
    for (head, body, style) in lines {
        if !head.is_empty() && head.width() + 2 + body.width() <= width {
            rows.push((head, body, style));
            continue;
        }
        if !head.is_empty() {
            rows.push((head, String::new(), style));
        }
        for part in workflow_check::wrap_words(&body, room) {
            rows.push(("", part, style));
        }
    }
    rows
}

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
    /// Follow an agent, or a running agent step, in the trace view; the workbench is parked the same way.
    OpenLive(crate::views::acpx_modal::LiveOpen),
    /// Copy text to the clipboard.
    Copy(String),
    /// Show this theme for the session; the panel popup stays open and the config file is not
    /// written.
    SetTheme(String),
}

/// Nothing opens the preview any more; the mouse wheel handler still names its scroll.
#[allow(dead_code)]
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
    /// The one-line file the library lists, when `path` is the file it re-exports.
    alias: Option<PathBuf>,
    /// What the file holds now; put back into the bench when a save cannot be written.
    on_disk: String,
    saving: Option<Save>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AskKind {
    Duplicate,
    Rename,
}

impl AskKind {
    fn question(self) -> &'static str {
        match self {
            AskKind::Duplicate => "Copy as",
            AskKind::Rename => "New name",
        }
    }
}

/// A workflow name being typed, on the notice row.
struct NameAsk {
    kind: AskKind,
    /// The file that is copied or renamed.
    source: PathBuf,
    text: String,
    error: Option<String>,
}

impl NameAsk {
    /// Only what a workflow name can hold is taken; a space or underscore becomes a hyphen.
    fn push(&mut self, ch: char) {
        let ch = match ch {
            ' ' | '_' => '-',
            other => other.to_ascii_lowercase(),
        };
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' {
            self.error = None;
            self.text.push(ch);
        }
    }
}

/// The runs of the workflow file at `path`, in the order given. Reads each run's folder, so it
/// is called on open and on the poll, never from render.
fn runs_of(runs: &[bundle::RunSummary], path: &Path) -> Vec<RunLine> {
    let canonical = std::fs::canonicalize(path).ok();
    runs.iter()
        .filter(|run| {
            bundle::flow_path(&run.dir).is_some_and(|flow| {
                flow == path
                    || canonical.as_ref().is_some_and(|real| {
                        *real == flow || std::fs::canonicalize(&flow).ok().as_ref() == Some(real)
                    })
            })
        })
        .map(|run| RunLine {
            result: workflow_library::LastResult::of(&run.status),
            started: workflow_library::short_date(run.started_ms),
            run_id: run.run_id.clone(),
        })
        .collect()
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
    /// The run the run screen is open on.
    live: Option<PathBuf>,
    design: Option<DesignForm>,
    /// The name being typed for a copy or a rename.
    ask: Option<NameAsk>,
    inspector: Option<Box<AcpxModalState>>,
    launch: Option<WorkbenchLaunch>,
    awaiting: bool,
    notice: Option<String>,
    /// The `g` menu over the current screen.
    menu: Option<ActionMenu>,
    /// The chat behind is empty, so the list is the home screen: Esc stays on it.
    is_home: bool,
    /// Which of Home's panels are on, and the `c` popup.
    panels: Panels,
    /// Where each screen's panel choices are kept; None in tests.
    panel_store: Option<PathBuf>,
    /// The list panel that the arrows and Enter act on.
    focus: usize,
    hub: Hub,
}

/// Home rereads the last results every this many one-second ticks.
const HOME_REFRESH_TICKS: u32 = 5;

impl WorkbenchState {
    /// Open on the library, discovering workflows under `cwd` and the home directory.
    pub fn open(cwd: PathBuf) -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut state = Self::empty(cwd, home, bundle::runs_base());
        state.runs_mirror = crate::piw::runtime::mirror_root();
        state.panel_store = panels::store_path();
        state.panels.remember_in(state.panel_store.clone());
        state.fix_focus();
        state.hub.live_checks = true;
        state.refresh_library();
        state
    }

    pub fn open_with(cwd: PathBuf, home: PathBuf, runs_base: Option<PathBuf>) -> Self {
        let mut state = Self::empty(cwd, home, runs_base);
        state.refresh_library();
        state
    }

    /// Home before anything is read from disk.
    fn empty(cwd: PathBuf, home: PathBuf, runs_base: Option<PathBuf>) -> Self {
        let library = WorkflowLibrary::new(Vec::new());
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
            ask: None,
            inspector: None,
            launch: None,
            awaiting: false,
            notice: None,
            menu: None,
            is_home: false,
            panels: Panels::new("home-v2", &HOME_PANELS),
            panel_store: None,
            focus: PANEL_LIVE,
            hub: Hub::default(),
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

    /// Open the run screen on this run. Returns false (with a notice) when it cannot be read.
    pub fn focus_run(&mut self, dir: &Path) -> bool {
        self.awaiting = false;
        self.drop_pending_route();
        self.open_run_screen(dir)
    }

    /// The one run screen, for a live or a finished run. Esc on it returns to where it was opened.
    fn open_run_screen(&mut self, dir: &Path) -> bool {
        if self.inspector.is_some() && self.live.as_deref() == Some(dir) {
            return true;
        }
        let mut state = AcpxModalState::open_for(self.runs_base.clone(), self.panel_store.clone());
        if !state.open_run_only(dir) {
            self.notice = Some(
                state
                    .notice()
                    .map(str::to_string)
                    .unwrap_or_else(|| "cannot open run".to_string()),
            );
            return false;
        }
        if self.inspector.is_some() {
            self.close_inspector();
        }
        let run_id = state
            .run_on_screen()
            .map(|(run, _)| run.summary.run_id.clone())
            .unwrap_or_else(|| "run".to_string());
        self.nav.push(Location::new(Route::Inspector { run_id }));
        self.inspector = Some(Box::new(state));
        self.live = Some(dir.to_path_buf());
        true
    }

    /// The run screen, while one is open.
    pub(crate) fn run_screen(&self) -> Option<&AcpxModalState> {
        self.inspector.as_deref()
    }

    pub(crate) fn run_screen_mut(&mut self) -> Option<&mut AcpxModalState> {
        self.inspector.as_deref_mut()
    }

    /// The one-second tick. True when something visible changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if self.inspector.is_none() && self.route() == Route::Library {
            self.ticks += 1;
            if self.ticks >= HOME_REFRESH_TICKS {
                self.ticks = 0;
                let before = self.library.entries().to_vec();
                let runs_before = self.hub.runs.clone();
                self.refresh_library();
                changed |= self.library.entries() != before.as_slice()
                    || self.hub.runs != runs_before;
            } else {
                changed |= self.refresh_subject();
            }
            changed |= self.poll_check();
        }
        if let Some(inspector) = self.inspector.as_mut() {
            changed |= inspector.poll();
        }
        if self.inspector.is_none()
            && matches!(self.route(), Route::Bench { .. })
            && self.bench.as_ref().is_some_and(|bench| bench.state.shows_runs())
        {
            self.ticks += 1;
            if self.ticks >= HOME_REFRESH_TICKS {
                self.ticks = 0;
                changed |= self.refresh_bench_runs();
            }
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
        if let Some(ask) = self.ask.as_mut() {
            text.chars().for_each(|ch| ask.push(ch));
            return Out::Changed;
        }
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
                self.move_in_panel(Move::By(if down { 1 } else { -1 }))
            }
            Route::Preview { .. } => {
                self.scroll_preview(if down { 3 } else { -3 });
                Out::Changed
            }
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
            // The panel popup stays open; the theme is applied behind it, for the session.
            if let Some(name) = inspector.take_theme() {
                return Out::SetTheme(name);
            }
            if inspector.take_ask_agent() {
                return self.ask_agent();
            }
            return self.map_inspector(outcome);
        }
        // The key list is showing: the arrows scroll it and any other key closes it.
        if self.panels.help_open() {
            self.panels.help_key(key);
            return Out::Changed;
        }
        if self.hub.delete.is_some() {
            return self.delete_key(key);
        }
        if self.ask.is_some() {
            return self.ask_key(key);
        }
        if self.design.is_some() {
            return self.design_key(key);
        }
        if self.panels.popup_open() {
            return self.panels_key(key);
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
        // `?` lists the keys of this screen wherever `g` has a menu for it.
        if is_plain(key) && key.code == KeyCode::Char('?') && self.menu_items().is_some() {
            self.panels.open_help();
            return Out::Changed;
        }
        if is_plain(key)
            && key.code == KeyCode::Char('g')
            && let Some(items) = self.menu_items()
        {
            self.menu = Some(ActionMenu::new("Menu", items));
            return Out::Changed;
        }
        match self.route() {
            Route::Library => self.library_key(key),
            Route::Configure { .. } => self.config_key(key),
            Route::Bench { .. } => self.bench_key(key),
            // The moment before a launched run can be read; the run screen opens then.
            Route::LiveRun { .. } if key.code == KeyCode::Esc => self.back(),
            Route::LiveRun { .. } => Out::Unchanged,
            Route::Preview { .. } | Route::Agent { .. } | Route::Inspector { .. } => self.back(),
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
        Some(match self.route() {
            Route::Library if self.searching => return None,
            Route::Library => {
                let mut items = Vec::new();
                let selected = self.library.selected_entry().is_some();
                items.push(MenuItem::section("Workflow"));
                if self.can_open() {
                    items.push(MenuItem::action("Open", KeyCode::Enter));
                }
                items.push(MenuItem::action("New workflow", ch('n')));
                items.push(MenuItem::action("Design one with an agent", ch('N')));
                if selected {
                    items.push(MenuItem::action("Revise with an agent", ch('e')));
                    items.push(MenuItem::action("Duplicate", ch('d')));
                    items.push(MenuItem::action("Delete", ch('X')));
                }
                items.push(MenuItem::section("Go to"));
                items.push(MenuItem::action("Latest run", ch('l')));
                items.push(MenuItem::action("All runs", ch('a')));
                items.push(MenuItem::action("Sessions", ch('s')));
                items.push(MenuItem::action("Go to the chat (alt+w returns)", ch('t')));
                items.push(MenuItem::section("View"));
                items.push(MenuItem::action("Filter the list", ch('/')));
                items.push(MenuItem::action("Refresh", ch('r')));
                items.push(MenuItem::action("Panels and theme", ch('c')));
                items.push(MenuItem::action("Every key", ch('?')));
                items
            }
            Route::Preview { .. } => return None,
            Route::Bench { .. } => return self.bench.as_ref()?.state.menu_items(),
            // A run is starting: the one thing to do is to go back.
            Route::LiveRun { .. } => vec![
                MenuItem::action("Back", KeyCode::Esc),
                MenuItem::action("Every key", ch('?')),
            ],
            // The launch inputs are typed text; the other two are left by any key.
            Route::Configure { .. } | Route::Agent { .. } | Route::Inspector { .. } => {
                return None;
            }
        })
    }

    /// Esc: pop the return stack. An empty stack closes the workbench.
    fn back(&mut self) -> WorkbenchOutcome {
        let from_run = matches!(self.route(), Route::LiveRun { .. });
        if from_run {
            self.awaiting = false;
            self.launch = None;
            self.live = None;
        }
        if matches!(self.route(), Route::Bench { .. }) {
            self.bench = None;
            self.refresh_library();
        }
        let popped = self.nav.back().is_some();
        // Back on the workflow's screen after a run: its recent runs have one more.
        if from_run && matches!(self.route(), Route::Bench { .. }) {
            self.refresh_bench_runs();
        }
        if popped {
            Out::Changed
        } else if self.is_home {
            Out::Unchanged
        } else {
            Out::Close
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
        if plain && let Some(outcome) = self.panel_switch_key(key) {
            return outcome;
        }
        match key.code {
            KeyCode::Esc => self.back(),
            KeyCode::Char('/') if plain => {
                self.show_panel(PANEL_LIBRARY);
                self.searching = true;
                Out::Changed
            }
            KeyCode::Tab => self.move_focus(true),
            KeyCode::BackTab => self.move_focus(false),
            KeyCode::Down | KeyCode::Char('j') if plain => self.move_in_panel(Move::By(1)),
            KeyCode::Up | KeyCode::Char('k') if plain => self.move_in_panel(Move::By(-1)),
            KeyCode::Home if plain => self.move_in_panel(Move::First),
            KeyCode::End | KeyCode::Char('G') if plain => self.move_in_panel(Move::Last),
            KeyCode::PageDown => self.move_in_panel(Move::By(PAGE as isize)),
            KeyCode::PageUp => self.move_in_panel(Move::By(-(PAGE as isize))),
            KeyCode::Enter => self.open_focused(),
            KeyCode::Char('a') if plain => self.open_inspector(None),
            KeyCode::Char('s') if plain => self.open_sessions(),
            KeyCode::Char('n') if plain => self.open_new_bench(),
            KeyCode::Char('N') => self.open_design(None, DesignMode::New),
            KeyCode::Char('e') if plain => {
                let entry = self.library.selected_entry().cloned();
                // The focus goes to the list whose row is acted on.
                if entry.is_some() {
                    self.show_panel(PANEL_LIBRARY);
                }
                self.open_design(entry, DesignMode::Revise)
            }
            KeyCode::Char('d') if plain => match self.library.selected_entry().cloned() {
                Some(entry) => {
                    // The focus goes to the list whose row is copied, so Enter after Esc opens
                    // that workflow.
                    self.show_panel(PANEL_LIBRARY);
                    self.ask_name(AskKind::Duplicate, entry.path, &entry.name)
                }
                None => {
                    self.notice = Some("select a workflow first".to_string());
                    Out::Changed
                }
            },
            KeyCode::Char('X') if plain => match self.library.selected_entry().cloned() {
                Some(entry) => {
                    // The focus goes to the list whose row is asked about.
                    self.show_panel(PANEL_LIBRARY);
                    self.hub.delete = Some((entry.path, entry.name));
                    Out::Changed
                }
                None => {
                    self.notice = Some("select a workflow first".to_string());
                    Out::Changed
                }
            },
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

    /// Find the workflows and the runs again. The runs are listed once, from the acpx folder and
    /// the workflow server's mirror, and feed both each workflow's last result and the panels.
    fn refresh_library(&mut self) {
        let entries = workflow_library::discover(&self.cwd, &self.home);
        let runs = crate::piw::runtime::list_runs_merged(
            self.runs_base.as_deref(),
            self.runs_mirror.as_deref(),
        );
        self.take_runs(entries, runs);
    }

    /// Give each workflow its last result from `runs`, newest first, and show them in the
    /// panels. A workflow whose file has moved since it ran is matched by its name.
    fn take_runs(&mut self, mut entries: Vec<Entry>, runs: Vec<bundle::RunSummary>) {
        workflow_library::apply_runs(&mut entries, &workflow_library::run_records(&runs));
        workflow_library::apply_runs_by_name(&mut entries, &runs);
        self.library.set_entries(entries);
        self.set_runs(runs);
    }

    fn open_bench(&mut self) -> WorkbenchOutcome {
        let Some(entry) = self.library.selected_entry().cloned() else {
            return Out::Unchanged;
        };
        // A one-line re-export opens as the file it points at: its steps are read and saved there.
        let target = reexport_target(&entry.path, &self.cwd, &self.home);
        let path = target.clone().unwrap_or_else(|| entry.path.clone());
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let state = BenchState::new(entry.name.clone(), text);
                let outcome = self.push_bench(entry.name, path.clone(), state, true);
                if target.is_some() {
                    if let Some(bench) = self.bench.as_mut() {
                        bench.alias = Some(entry.path);
                    }
                    self.load_bench_runs();
                    self.notice = Some(format!(
                        "its steps are in {}; changes are written there",
                        path.display()
                    ));
                }
                outcome
            }
            Err(error) => {
                self.notice = Some(format!("cannot read {}: {error}", path.display()));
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
        self.set_bench(path, state, exists);
        self.nav.push(Location::new(Route::Bench { workflow: name }));
        Out::Changed
    }

    /// Put a workflow on the bench, with its panel choices and its past runs.
    fn set_bench(&mut self, path: PathBuf, mut state: BenchState, exists: bool) {
        state.remember_panels(self.panel_store.clone());
        let on_disk = if exists { state.source().to_string() } else { String::new() };
        self.bench = Some(Bench {
            state,
            path,
            alias: None,
            on_disk,
            saving: None,
        });
        self.load_bench_runs();
    }

    /// Open this workflow on the bench: in place of the one that is open, else on top of Home.
    fn show_bench(&mut self, name: String, path: PathBuf, state: BenchState) {
        if matches!(self.route(), Route::Bench { .. }) {
            self.set_bench(path, state, true);
            self.set_bench_route(name);
        } else {
            self.push_bench(name, path, state, true);
        }
    }

    fn set_bench_route(&mut self, name: String) {
        if let Some(location) = self.nav.current_mut() {
            location.route = Route::Bench { workflow: name };
        }
    }

    /// Give the bench the runs of its workflow, from the runs already listed. True when they
    /// changed.
    fn load_bench_runs(&mut self) -> bool {
        let Some((path, alias)) =
            self.bench.as_ref().map(|bench| (bench.path.clone(), bench.alias.clone()))
        else {
            return false;
        };
        let mut lines = runs_of(&self.hub.runs, &path);
        // Runs started from the one-line file are this workflow's runs too.
        if let Some(alias) = alias {
            for line in runs_of(&self.hub.runs, &alias) {
                if !lines.iter().any(|known| known.run_id == line.run_id) {
                    lines.push(line);
                }
            }
            let runs = &self.hub.runs;
            lines.sort_by_key(|line| {
                runs.iter().position(|run| run.run_id == line.run_id).unwrap_or(usize::MAX)
            });
        }
        self.bench.as_mut().is_some_and(|bench| bench.state.set_runs(lines))
    }

    /// List the runs again, from the acpx folder and the workflow server's mirror, and give the
    /// bench those of its workflow.
    fn refresh_bench_runs(&mut self) -> bool {
        let runs = crate::piw::runtime::list_runs_merged(
            self.runs_base.as_deref(),
            self.runs_mirror.as_deref(),
        );
        self.set_runs(runs);
        self.load_bench_runs()
    }

    /// The open workflow as a library entry.
    fn bench_entry(&self) -> Option<Entry> {
        let bench = self.bench.as_ref()?;
        Some(Entry {
            name: bench.state.name().to_string(),
            path: bench.path.clone(),
            source: String::new(),
            last_status: None,
            last_started_ms: None,
        })
    }

    /// `e` on the bench: draft a request for an agent to change this workflow.
    fn design_from_bench(&mut self) -> WorkbenchOutcome {
        let Some(bench) = self.bench.as_ref() else {
            return Out::Unchanged;
        };
        if bench.on_disk.is_empty() {
            return self.open_design(None, DesignMode::New);
        }
        let entry = self.bench_entry();
        self.open_design(entry, DesignMode::Revise)
    }

    /// `d` and `R` on the bench: ask for the name of the copy, or the new name.
    fn ask_bench_name(&mut self, kind: AskKind) -> WorkbenchOutcome {
        let Some(bench) = self.bench.as_ref() else {
            return Out::Unchanged;
        };
        if kind == AskKind::Duplicate && bench.on_disk.is_empty() {
            self.notice = Some("add a step before copying".to_string());
            return Out::Changed;
        }
        let (path, name) = (bench.path.clone(), bench.state.name().to_string());
        self.ask_name(kind, path, &name)
    }

    fn ask_name(&mut self, kind: AskKind, source: PathBuf, name: &str) -> WorkbenchOutcome {
        let text = match kind {
            AskKind::Duplicate => format!("{name}-copy"),
            AskKind::Rename => name.to_string(),
        };
        self.ask = Some(NameAsk { kind, source, text, error: None });
        Out::Changed
    }

    fn ask_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        let Some(ask) = self.ask.as_mut() else {
            return Out::Unchanged;
        };
        match key.code {
            KeyCode::Esc => {
                self.ask = None;
                Out::Changed
            }
            KeyCode::Enter => self.submit_ask(),
            KeyCode::Backspace => {
                ask.error = None;
                ask.text.pop();
                Out::Changed
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                ask.error = None;
                ask.text.clear();
                Out::Changed
            }
            KeyCode::Char(ch) if is_plain(key) => {
                ask.push(ch);
                Out::Changed
            }
            _ => Out::Unchanged,
        }
    }

    /// Enter on the name: copy or rename. A name that cannot be used keeps the question open.
    fn submit_ask(&mut self) -> WorkbenchOutcome {
        let Some(ask) = self.ask.take() else {
            return Out::Unchanged;
        };
        let name = ask.text.trim().to_string();
        let result = match ask.kind {
            AskKind::Duplicate => self.duplicate(&ask.source, &name),
            AskKind::Rename => self.rename_bench(&name),
        };
        if let Err(error) = result {
            self.ask = Some(NameAsk { error: Some(error), ..ask });
        }
        Out::Changed
    }

    /// Copy the file under `name`, beside the original, and open the copy.
    fn duplicate(&mut self, source: &Path, name: &str) -> Result<(), String> {
        // A one-line re-export is copied as the file it points at, so the copy has the steps.
        let real = reexport_target(source, &self.cwd, &self.home);
        let (path, text) =
            workflow_check::copy_workflow(real.as_deref().unwrap_or(source), name)?;
        let notice = format!("copied to {}", path.display());
        let state = BenchState::new(name.to_string(), text);
        self.show_bench(name.to_string(), path, state);
        self.refresh_library();
        self.load_bench_runs();
        self.notice = Some(notice);
        Ok(())
    }

    /// Rename the open workflow. One that is not on disk yet only changes where it will be written.
    fn rename_bench(&mut self, name: &str) -> Result<(), String> {
        let Some(bench) = self.bench.as_mut() else {
            return Ok(());
        };
        let old = bench.state.name().to_string();
        if name == old {
            return Ok(());
        }
        let text = if bench.on_disk.is_empty() {
            bench.path = workflow_check::new_workflow_path(&self.cwd, name)?;
            workflow_source::rename_workflow(bench.state.source(), &old, name)
        } else if let Some(alias) = bench.alias.clone() {
            // The listed file is the one-line re-export: it takes the new name, and the file
            // with the steps stays where it is.
            let (path, _) = workflow_check::rename_workflow_file(&alias, name)?;
            bench.alias = Some(path);
            bench.state.source().to_string()
        } else {
            let (path, text) = workflow_check::rename_workflow_file(&bench.path, name)?;
            bench.path = path;
            bench.on_disk = text.clone();
            bench.saving = None;
            text
        };
        bench.state.set_name(name.to_string());
        bench.state.set_source(text);
        self.set_bench_route(name.to_string());
        self.refresh_library();
        self.load_bench_runs();
        self.notice = Some(format!("renamed to {name}"));
        Ok(())
    }

    fn bench_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        let Some(bench) = self.bench.as_mut() else {
            return self.back();
        };
        if key.code == KeyCode::F(4) {
            return self.open_inspector(None);
        }
        // `a`, `s`, `d` and `X` come back from the step list as outcomes: in a popup or an
        // editor the letter is text.
        let outcome = bench.state.handle_key(key);
        self.bench_outcome(outcome)
    }

    /// `X` on the bench: ask before the workflow's file is deleted.
    fn ask_bench_delete(&mut self) -> WorkbenchOutcome {
        let Some(bench) = self.bench.as_ref() else {
            return Out::Unchanged;
        };
        if bench.on_disk.is_empty() {
            self.notice = Some("this workflow is not on disk yet; Esc leaves it".to_string());
            return Out::Changed;
        }
        self.hub.delete = Some((bench.path.clone(), bench.state.name().to_string()));
        Out::Changed
    }

    /// The question before a delete: only `y` deletes, and Esc or `n` keeps the file.
    fn delete_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        if key.kind == KeyEventKind::Release {
            return Out::Unchanged;
        }
        match key.code {
            KeyCode::Char('y') if is_plain(key) => self.delete_asked(),
            KeyCode::Esc | KeyCode::Char('n') => {
                self.hub.delete = None;
                Out::Changed
            }
            _ => Out::Unchanged,
        }
    }

    /// Delete the file that was asked about. From the workflow's screen this goes back to Home.
    fn delete_asked(&mut self) -> WorkbenchOutcome {
        let Some((path, name)) = self.hub.delete.take() else {
            return Out::Unchanged;
        };
        match workflow_check::delete_workflow_file(&path) {
            Ok(()) => {
                if matches!(self.route(), Route::Bench { .. }) {
                    // Leaves the bench and reads the workflows again.
                    self.back();
                } else {
                    self.refresh_library();
                }
                self.notice = Some(format!("deleted {name}"));
            }
            Err(error) => self.notice = Some(error),
        }
        Out::Changed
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
            BenchOutcome::Duplicate => self.ask_bench_name(AskKind::Duplicate),
            BenchOutcome::Rename => self.ask_bench_name(AskKind::Rename),
            BenchOutcome::Design => self.design_from_bench(),
            BenchOutcome::Delete => self.delete_from_bench(),
            BenchOutcome::AllRuns => self.open_inspector(None),
            BenchOutcome::Sessions => self.open_sessions(),
            BenchOutcome::Theme(name) => Out::SetTheme(name),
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
        // The file changed outside the program: keep that text, not ours.
        if !bench.on_disk.is_empty() {
            if let Ok(now) = std::fs::read_to_string(&bench.path) {
                if now != bench.on_disk {
                    bench.on_disk = now.clone();
                    bench.state.set_source(now);
                    bench.state.set_notice(Some(
                        "the file changed outside; it is reloaded, make the change again"
                            .to_string(),
                    ));
                    return;
                }
            }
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

    /// `r` on the bench: ask for the run's inputs first; approving them starts the run.
    fn run_from_bench(&mut self) -> WorkbenchOutcome {
        let Some(bench) = self.bench.as_ref() else {
            return Out::Unchanged;
        };
        if bench.on_disk.is_empty() {
            self.notice = Some("add a step before running".to_string());
            return Out::Changed;
        }
        let source = match bench.alias.as_deref() {
            Some(alias) => linked_source(alias, &bench.path),
            None => preview_source(&self.cwd, &bench.path),
        };
        match self.bench_entry() {
            Some(entry) => self.open_config(entry, source),
            None => Out::Unchanged,
        }
    }

    /// `X` on the bench. A workflow opened through a one-line re-export is not deleted from
    /// here: the open file is the one with the steps, and the listed one is deleted on Home.
    fn delete_from_bench(&mut self) -> WorkbenchOutcome {
        if self.bench.as_ref().is_some_and(|bench| bench.alias.is_some()) {
            self.notice = Some(
                "this workflow is a link to another file; delete it from the workflow library"
                    .to_string(),
            );
            return Out::Changed;
        }
        self.ask_bench_delete()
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

    fn scroll_preview(&mut self, delta: isize) {
        if let Some(preview) = self.preview.as_mut() {
            preview.scroll = preview.scroll.saturating_add_signed(delta);
        }
    }

    /// Ask for a run's inputs, from the hints in the workflow file. Approving them starts it.
    fn open_config(&mut self, entry: Entry, source: Result<String, String>) -> WorkbenchOutcome {
        let source = match source {
            Ok(source) => source,
            Err(error) => {
                self.notice = Some(error);
                return Out::Changed;
            }
        };
        // The file's hints, or else the inputs its code reads; those hold Enter until set.
        let inputs = super::workflow_inputs::read(&source);
        let mut editor = WorkflowConfigEditor::new(entry.name.clone(), inputs.fields);
        if inputs.from_code {
            editor = editor.read_from_code(inputs.in_json);
        }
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
                // Leave Configure so Esc from the live view returns to the workflow's screen.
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
        match self.hub.runs.first().map(|run| run.dir.clone()) {
            Some(dir) => {
                self.focus_run(&dir);
            }
            None => self.notice = Some("no runs yet".to_string()),
        }
        Out::Changed
    }

    /// `a` on the run screen: draft a request to an agent about the run and its selected step.
    fn ask_agent(&mut self) -> WorkbenchOutcome {
        let Some((run, step)) =
            self.inspector.as_ref().and_then(|inspector| inspector.run_on_screen())
        else {
            return Out::Unchanged;
        };
        let source = bundle::flow_path(&run.summary.dir);
        Out::Draft(workflow_agent::agent_prompt(
            &run.summary.flow_name,
            source.as_deref(),
            Some(run),
            step,
            "",
        ))
    }

    // ---- F4 inspector ------------------------------------------------------------------------

    /// A run opens the run screen; no run opens the list of all runs.
    fn open_inspector(&mut self, dir: Option<PathBuf>) -> WorkbenchOutcome {
        match dir {
            Some(dir) => {
                self.open_run_screen(&dir);
            }
            None => {
                let mut state =
                    AcpxModalState::open_for(self.runs_base.clone(), self.panel_store.clone());
                // The list reads the folders Home reads, so a run listed here is listed there.
                state.set_runs_mirror(self.runs_mirror.clone());
                self.nav.push(Location::new(Route::Inspector { run_id: "ledger".to_string() }));
                self.inspector = Some(Box::new(state));
            }
        }
        Out::Changed
    }

    /// The list of all runs, opened on the sessions.
    fn open_sessions(&mut self) -> WorkbenchOutcome {
        let outcome = self.open_inspector(None);
        if let Some(inspector) = self.inspector.as_mut() {
            inspector.show_sessions();
        }
        outcome
    }

    /// The name of the screen that is showing and its keys, for `?`.
    fn help_keys(&self) -> (&'static str, Vec<(&'static str, &'static str)>) {
        if let (Route::Bench { .. }, Some(bench)) = (self.route(), self.bench.as_ref()) {
            return ("Workflow", bench.state.help_keys().to_vec());
        }
        if matches!(self.route(), Route::LiveRun { .. }) {
            return (
                "Starting a run",
                vec![("Esc", "Back"), ("g", "Menu of the actions here"), ("?", "These keys")],
            );
        }
        let mut keys = HOME_KEYS.to_vec();
        if !self.is_home {
            keys.push(("Esc", "Close"));
        }
        ("Home", keys)
    }

    fn close_inspector(&mut self) -> WorkbenchOutcome {
        self.release();
        self.inspector = None;
        self.live = None;
        if !self.awaiting {
            self.launch = None;
        }
        if matches!(
            self.nav.current().map(|l| &l.route),
            Some(Route::Inspector { .. })
        ) {
            self.nav.back();
        }
        // Back on the workflow's screen after a run: its recent runs have one more.
        if matches!(self.route(), Route::Bench { .. }) {
            self.refresh_bench_runs();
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
            AcpxOutcome::OpenLive(open) => Out::OpenLive(open),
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
            Route::Library | Route::Preview { .. } | Route::Bench { .. } => {
                "Workflows".to_string()
            }
            Route::Configure { workflow } => match workflow.strip_prefix(DESIGN_ROUTE_PREFIX) {
                Some(mode) => format!("Workflows › design ({mode})"),
                None => format!("Workflows › {workflow} › launch"),
            },
            Route::LiveRun { .. } => "Workflows › starting a run".to_string(),
            Route::Agent { .. } | Route::Inspector { .. } => "Workflows".to_string(),
        }
    }

    fn shortcut_labels(&self) -> Vec<String> {
        if self.panels.help_open() {
            return vec!["j/k scroll".to_string(), "Esc close".to_string()];
        }
        if self.menu.is_some() {
            return vec!["\u{21B5} choose".to_string(), "Esc close".to_string()];
        }
        if self.panels.popup_open() {
            return vec!["Space change".to_string(), "Esc close".to_string()];
        }
        if self.hub.delete.is_some() {
            return vec!["y delete".to_string(), "Esc keep".to_string()];
        }
        // The launch screen's keys depend on what is being edited in it.
        if self.ask.is_none()
            && self.design.is_none()
            && let (Route::Configure { .. }, Some(editor)) = (self.route(), self.config.as_ref())
        {
            return editor.shortcut_labels();
        }
        if let Some(ask) = self.ask.as_ref() {
            let enter = match ask.kind {
                AskKind::Duplicate => "\u{21B5} copy",
                AskKind::Rename => "\u{21B5} rename",
            };
            return vec![enter.to_string(), "Esc cancel".to_string()];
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
                // One row at 80 columns.
                Route::Library if self.is_home => &[
                    "1-6 panels",
                    "c config",
                    "Tab panel",
                    "↵ open",
                    "g menu",
                    "? keys",
                    "Ctrl+D×2 quit",
                ],
                Route::Library => {
                    &["1-6 panels", "c config", "Tab panel", "↵ open", "g menu", "? keys"]
                }
                Route::Configure { .. } => &["Esc back"],
                Route::Bench { .. } | Route::Preview { .. } => &["Esc back"],
                Route::LiveRun { .. } => &["Esc back", "g menu"],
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

/// The file a workflow file re-exports its default from, when that is all it does:
/// `export { default } from "./x.workflow.ts";`, with a relative or an absolute path. Only a
/// workflow file under the project, the home folder or a repository in `<home>/repos` is
/// followed, and a file with steps of its own is never followed. TypeScript is never evaluated.
fn reexport_target(path: &Path, cwd: &Path, home: &Path) -> Option<PathBuf> {
    let source = read_source(path).ok()?;
    if workflow_source::read_steps(&source).is_ok() {
        return None;
    }
    let spec = source.lines().find_map(reexport_spec)?;
    let from = path.canonicalize().ok()?;
    let file = if Path::new(spec).is_absolute() {
        PathBuf::from(spec)
    } else if spec.starts_with('.') {
        from.parent()?.join(spec)
    } else {
        return None;
    };
    let file = file.canonicalize().ok()?;
    let name = file.file_name()?.to_str()?;
    if file == from || !file.is_file() || workflow_library::workflow_file_stem(name).is_none() {
        return None;
    }
    let mut roots = vec![cwd.to_path_buf(), home.to_path_buf()];
    // A repository may be a link to a folder kept elsewhere.
    if let Ok(repos) = std::fs::read_dir(home.join("repos")) {
        roots.extend(repos.filter_map(Result::ok).map(|entry| entry.path()));
    }
    roots
        .iter()
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| file.starts_with(root))
        .then_some(file)
}

/// The path in `export { default } from "<path>";`, in either kind of quotes.
fn reexport_spec(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix("export")?.trim_start().strip_prefix('{')?;
    let (names, rest) = rest.split_once('}')?;
    if names.trim() != "default" {
        return None;
    }
    let spec = rest.trim_start().strip_prefix("from")?.trim().trim_end_matches(';').trim_end();
    let quote = spec.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    spec.strip_prefix(quote)?.strip_suffix(quote)
}

/// The text a run's inputs are read from when the listed file is a one-line re-export: that
/// file's leading comments, where its input hints are, then the file it points at.
fn linked_source(alias: &Path, real: &Path) -> Result<String, String> {
    let head = read_source(alias)?;
    let mut source = String::new();
    let leading = head.lines().take_while(|line| {
        let line = line.trim();
        line.is_empty() || line.starts_with("//")
    });
    for line in leading {
        source.push_str(line);
        source.push('\n');
    }
    source.push_str(&read_source(real)?);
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

/// Home's keys, for `?`.
const HOME_KEYS: &[(&str, &str)] = &[
    ("1-6", "Turn a panel on or off"),
    ("c", "Panels and theme"),
    ("Tab / Shift+Tab", "Next / previous panel"),
    ("j / k / ↑ / ↓", "Move in the list, or scroll the panel"),
    ("PgUp / PgDn", "Move by a page"),
    ("Home / End / G", "First / last row"),
    ("Enter", "Open the workflow or the run"),
    ("a / F4", "All runs"),
    ("s", "Sessions"),
    ("l", "Latest run"),
    ("n", "New workflow"),
    ("N", "Design one with an agent"),
    ("e", "Revise the workflow with an agent"),
    ("d", "Duplicate the workflow"),
    ("X", "Delete the workflow"),
    ("/", "Filter the workflows"),
    ("r", "Read the workflows and runs again"),
    ("t", "Go to the chat"),
    ("g", "Menu of the actions here"),
    ("?", "These keys"),
];

#[cfg(test)]
mod runs_sessions_and_help_tests {
    use super::*;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn home(dir: &Path) -> WorkbenchState {
        WorkbenchState::open_with(dir.to_path_buf(), dir.to_path_buf(), None)
    }

    fn drawn(state: &mut WorkbenchState, width: u16, height: u16) -> String {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        render_workbench_modal(&mut buf, area, state, false);
        (0..height)
            .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_plain_letter_on_home_opens_all_runs_and_another_opens_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = home(dir.path());
        state.handle_key(&press(KeyCode::Char('a')));
        assert!(state.inspector.as_ref().is_some_and(|list| !list.showing_sessions()));
        state.handle_key(&press(KeyCode::Esc));
        assert!(state.inspector.is_none());

        state.handle_key(&press(KeyCode::Char('s')));
        assert!(state.inspector.as_ref().is_some_and(|list| list.showing_sessions()));
        // Inside the list, `a` and `s` go between the two without leaving it.
        state.handle_key(&press(KeyCode::Char('a')));
        assert!(state.inspector.as_ref().is_some_and(|list| !list.showing_sessions()));
        state.handle_key(&press(KeyCode::Esc));
        assert!(state.inspector.is_none());

        // F4 still opens all runs.
        state.handle_key(&press(KeyCode::F(4)));
        assert!(state.inspector.as_ref().is_some_and(|list| !list.showing_sessions()));
    }

    #[test]
    fn question_mark_on_home_lists_homes_keys_and_no_others() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = home(dir.path());
        state.handle_key(&press(KeyCode::Char('?')));
        assert!(state.panels.help_open());
        assert!(state.menu.is_none());
        assert_eq!(state.shortcut_labels(), vec!["j/k scroll", "Esc close"]);
        let text = drawn(&mut state, 110, 40);
        assert!(text.contains("Keys \u{00B7} Home"), "{text}");
        assert!(text.contains("Latest run") && text.contains("Sessions"), "{text}");
        assert!(!text.contains("Add a step"), "{text}");
        assert!(!text.contains("Hide this run"), "{text}");
        // A key that would act on Home only closes the list.
        state.handle_key(&press(KeyCode::Char('a')));
        assert!(!state.panels.help_open());
        assert!(state.inspector.is_none());
    }

    #[test]
    fn g_still_opens_the_menu_and_it_has_sessions_and_every_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = home(dir.path());
        state.handle_key(&press(KeyCode::Char('g')));
        assert!(state.menu.is_some());
        let text = drawn(&mut state, 110, 40);
        assert!(text.contains("All runs") && text.contains("Sessions"), "{text}");
        assert!(text.contains("Every key"), "{text}");
        // Its `s` row opens the sessions.
        state.handle_key(&press(KeyCode::Char('s')));
        assert!(state.inspector.as_ref().is_some_and(|list| list.showing_sessions()));
    }
}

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
    // Home and a workflow's screen are named by their panels; the other screens keep a title row.
    let title = if state.design.is_none()
        && matches!(
            state.route(),
            Route::Library | Route::Bench { .. } | Route::Configure { .. }
        )
    {
        String::new()
    } else {
        state.title()
    };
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
    // No frame around the panels: each draws its own, and the keys take one row.
    let Some(ModalContentArea { content, .. }) =
        modal_window::render_frameless_window(buf, full_area, &mut state.window, &config, &theme)
    else {
        return;
    };
    if content.height < 3 || content.width < 20 {
        return;
    }

    // The last row is reserved for a one-line notice.
    let body = Rect::new(content.x, content.y, content.width, content.height - 1);
    // The notice lines up with the keys below it.
    let content = Rect::new(content.x + 1, content.y, content.width - 2, content.height);
    if state.panels.help_open() {
        let (title, keys) = state.help_keys();
        state.panels.render_help(buf, body, title, &keys, &theme);
    } else if state.design.is_some() {
        state.render_design(buf, body, &theme);
    } else {
        match state.route() {
            Route::Library => state.render_library(buf, body, &theme),
            Route::Configure { .. } => state.render_config(buf, body, &theme),
            Route::Bench { .. } => {
                if let Some(bench) = state.bench.as_mut() {
                    bench.state.render(buf, body, &theme);
                }
            }
            Route::LiveRun { .. } => state.render_starting(buf, body, &theme),
            Route::Preview { .. } | Route::Agent { .. } | Route::Inspector { .. } => {}
        }
    }
    if let Some(menu) = state.menu.as_ref() {
        menu.render(buf, body, &theme);
    }
    state.panels.render_popup(buf, body, &theme);
    if let Some((_, name)) = state.hub.delete.as_ref() {
        let y = content.y + content.height - 1;
        let line = format!("Delete {name}? Its file is removed from the disk.");
        put(buf, content.x, y, content.width, &line, Style::default().fg(theme.warning));
        return;
    }
    if let Some(ask) = state.ask.as_ref() {
        let y = content.y + content.height - 1;
        let line = format!("{}: {}\u{258F}", ask.kind.question(), ask.text);
        put(buf, content.x, y, content.width, &line, Style::default().fg(theme.text_primary));
        if let Some(error) = ask.error.as_deref() {
            let at = line.width() as u16 + 2;
            if at < content.width {
                let style = Style::default().fg(theme.warning);
                put(buf, content.x + at, y, content.width - at, error, style);
            }
        }
        return;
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
pub(super) fn library_result_style(
    result: Option<workflow_library::LastResult>,
    theme: &Theme,
) -> Style {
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
    // ---- Home panels -------------------------------------------------------------------------

    /// The run highlighted in the live panel.
    fn live_run(&self) -> Option<&bundle::RunSummary> {
        self.hub
            .live
            .get(self.hub.live_selected)
            .and_then(|&index| self.hub.runs.get(index))
    }

    /// Take a fresh list of runs, newest first, and keep the highlighted ones highlighted.
    fn set_runs(&mut self, runs: Vec<bundle::RunSummary>) {
        let now = now_ms();
        let kept_run = (self.hub.runs_selected > 0)
            .then(|| self.hub.runs.get(self.hub.runs_selected).map(|run| run.dir.clone()))
            .flatten();
        let kept_live = self.live_run().map(|run| run.dir.clone());
        let mut live: Vec<usize> = runs
            .iter()
            .enumerate()
            .filter(|(_, run)| is_live(run, now))
            .map(|(index, _)| index)
            .collect();
        // Running runs come before those that wait, each still newest first, so the first read
        // starts on a running run.
        live.sort_by_key(|&index| runs[index].status != bundle::RunStatus::Running);
        if live.is_empty() && !runs.is_empty() {
            live.push(0);
        }
        self.hub.runs_selected = kept_run
            .and_then(|dir| runs.iter().position(|run| run.dir == dir))
            .unwrap_or(0);
        self.hub.live_selected = kept_live
            .and_then(|dir| live.iter().position(|&index| runs[index].dir == dir))
            .unwrap_or(0);
        self.hub.live = live;
        self.hub.runs = runs;
        self.load_subject();
    }

    /// Read the run the steps and models panels are about. A finished run is read once.
    fn load_subject(&mut self) {
        let Some(summary) = self.live_run() else {
            self.hub.subject = None;
            self.hub.subject_name.clear();
            self.hub.steps.clear();
            return;
        };
        let dir = summary.dir.clone();
        let name = run_name(summary).to_string();
        let settled = !matches!(
            summary.status,
            bundle::RunStatus::Running | bundle::RunStatus::Waiting | bundle::RunStatus::Unknown
        );
        let same = self
            .hub
            .subject
            .as_ref()
            .is_some_and(|run| run.summary.dir == dir && run.summary.status == summary.status);
        if same && settled {
            return;
        }
        // Another run: the models panel follows it from its current step again.
        if !self.hub.subject.as_ref().is_some_and(|run| run.summary.dir == dir) {
            self.hub.models_scroll = None;
        }
        self.hub.subject_name = name;
        self.hub.subject = bundle::load_run(&dir).ok();
        self.hub.steps = self.hub.subject.as_ref().map(step_rows).unwrap_or_default();
    }

    /// Between full reads, follow a run that is still going. True when its steps changed.
    fn refresh_subject(&mut self) -> bool {
        let Some(run) = self.hub.subject.as_mut() else {
            return false;
        };
        let going = matches!(
            run.summary.status,
            bundle::RunStatus::Running | bundle::RunStatus::Waiting | bundle::RunStatus::Unknown
        );
        if !going || !bundle::refresh(run) {
            return false;
        }
        self.hub.steps = step_rows(run);
        true
    }

    /// Collect a finished check and start the next one that is needed.
    fn poll_check(&mut self) -> bool {
        let done = self.hub.checking.as_mut().and_then(|(_, _, check)| check.poll());
        let mut changed = false;
        if let Some(state) = done
            && let Some((path, mtime, _)) = self.hub.checking.take()
        {
            self.hub.checks.insert(path, (mtime, state));
            changed = true;
        }
        self.ensure_check();
        changed
    }

    /// Check the highlighted workflow when the check panel is on and its file has changed since
    /// its last check. One check at a time; called from the poll, never from render.
    fn ensure_check(&mut self) {
        if !self.hub.live_checks
            || !self.panels.is_on(PANEL_CHECK)
            || self.hub.checking.is_some()
        {
            return;
        }
        let Some(entry) = self.library.selected_entry() else {
            return;
        };
        let path = entry.path.clone();
        let mtime = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok();
        if self.hub.checks.get(&path).is_some_and(|(at, _)| *at == mtime) {
            return;
        }
        let cwd = workflow_cwd(&path, &self.cwd);
        let check = Check::start(&path, &cwd);
        self.hub.checking = Some((path, mtime, check));
    }

    /// A number key or `c` on Home; None for any other key.
    fn panel_switch_key(&mut self, key: &KeyEvent) -> Option<WorkbenchOutcome> {
        let outcome = self.panels.handle_key(key);
        self.after_panels(outcome)
    }

    /// The panel popup is open and takes every key.
    fn panels_key(&mut self, key: &KeyEvent) -> WorkbenchOutcome {
        let outcome = self.panels.handle_key(key);
        self.after_panels(outcome).unwrap_or(Out::Unchanged)
    }

    fn after_panels(&mut self, outcome: PanelsKey) -> Option<WorkbenchOutcome> {
        match outcome {
            PanelsKey::Unhandled => None,
            PanelsKey::Changed => Some(Out::Changed),
            PanelsKey::Toggled(index) => {
                self.panel_toggled(index);
                Some(Out::Changed)
            }
            PanelsKey::Theme(name) => Some(Out::SetTheme(name)),
        }
    }

    fn panel_toggled(&mut self, index: usize) {
        if self.panels.is_on(index) && LIST_PANELS.contains(&index) {
            self.focus = index;
        } else {
            self.fix_focus();
        }
        if let Some(error) = self.panels.take_error() {
            self.notice = Some(error);
        }
        if index == PANEL_CHECK {
            self.ensure_check();
        }
    }

    /// Turn a list panel on if it is off, and put the focus on it.
    fn show_panel(&mut self, index: usize) {
        self.panels.set(index, true);
        self.focus = index;
        if let Some(error) = self.panels.take_error() {
            self.notice = Some(error);
        }
    }

    /// Keep the focus on a list panel that is on.
    fn fix_focus(&mut self) {
        if self.panels.is_on(self.focus) && LIST_PANELS.contains(&self.focus) {
            return;
        }
        if let Some(first) = LIST_PANELS.iter().copied().find(|&index| self.panels.is_on(index)) {
            self.focus = first;
        }
    }

    fn move_focus(&mut self, forward: bool) -> WorkbenchOutcome {
        let on: Vec<usize> = LIST_PANELS
            .iter()
            .copied()
            .filter(|&index| self.panels.is_on(index))
            .collect();
        if on.len() < 2 {
            return Out::Unchanged;
        }
        let at = on.iter().position(|&index| index == self.focus).unwrap_or(0);
        let next = if forward { (at + 1) % on.len() } else { (at + on.len() - 1) % on.len() };
        self.focus = on[next];
        Out::Changed
    }

    /// Move the highlight of the list panel in focus.
    fn move_in_panel(&mut self, step: Move) -> WorkbenchOutcome {
        if !self.panels.is_on(self.focus) {
            return Out::Unchanged;
        }
        match self.focus {
            PANEL_LIBRARY => {
                match step {
                    Move::By(1) => self.library.select_next(),
                    Move::By(-1) => self.library.select_previous(),
                    Move::By(delta) => self.library.select_page(delta.unsigned_abs(), delta > 0),
                    Move::First => self.library.select_first(),
                    Move::Last => self.library.select_last(),
                }
                // The check is about another workflow now: it starts at its top.
                self.hub.check_scroll = 0;
                Out::Changed
            }
            PANEL_RUNS => {
                self.hub.runs_selected = step.apply(self.hub.runs_selected, self.hub.runs.len());
                Out::Changed
            }
            PANEL_LIVE => {
                let next = step.apply(self.hub.live_selected, self.hub.live.len());
                if next != self.hub.live_selected {
                    self.hub.live_selected = next;
                    self.load_subject();
                }
                Out::Changed
            }
            PANEL_MODELS => {
                let at = self.hub.models_scroll.unwrap_or(self.hub.models_first);
                self.hub.models_scroll = Some(step.scroll(at));
                Out::Changed
            }
            PANEL_CHECK => {
                self.hub.check_scroll = step.scroll(self.hub.check_scroll);
                Out::Changed
            }
            _ => Out::Unchanged,
        }
    }

    /// Whether Enter has something to open in the panel in focus.
    fn can_open(&self) -> bool {
        if !self.panels.is_on(self.focus) {
            return false;
        }
        match self.focus {
            PANEL_LIBRARY | PANEL_CHECK => self.library.selected_entry().is_some(),
            PANEL_LIVE | PANEL_MODELS => self.live_run().is_some(),
            PANEL_RUNS => self.hub.runs.get(self.hub.runs_selected).is_some(),
            _ => false,
        }
    }

    /// Enter: a workflow opens its one screen, a run opens the run screen.
    fn open_focused(&mut self) -> WorkbenchOutcome {
        if !self.panels.is_on(self.focus) {
            return Out::Unchanged;
        }
        let run = match self.focus {
            // The check is about the highlighted workflow, and the models about the live run.
            PANEL_LIBRARY | PANEL_CHECK => return self.open_bench(),
            PANEL_LIVE | PANEL_MODELS => self.live_run(),
            PANEL_RUNS => self.hub.runs.get(self.hub.runs_selected),
            _ => None,
        };
        match run.map(|run| run.dir.clone()) {
            Some(dir) => self.open_inspector(Some(dir)),
            None => Out::Unchanged,
        }
    }

    fn panel_title(&self, index: usize) -> String {
        let label = HOME_PANELS[index].label;
        match index {
            PANEL_LIVE if !self.hub.runs.is_empty() => {
                let going = self
                    .hub
                    .live
                    .iter()
                    .filter_map(|&at| self.hub.runs.get(at))
                    .any(|run| is_live(run, now_ms()));
                if going { "Current run · live" } else { "Current run · latest" }.to_string()
            }
            PANEL_STEPS | PANEL_MODELS if !self.hub.subject_name.is_empty() => {
                format!("{label} · {}", self.hub.subject_name)
            }
            PANEL_CHECK => match self.library.selected_entry() {
                Some(entry) => format!("{label} · {}", entry.name),
                None => label.to_string(),
            },
            _ => label.to_string(),
        }
    }

    /// The rows each panel has to show, so one with little leaves its space to the others.
    fn panel_wants(&self, area: Rect, theme: &Theme) -> Vec<(usize, u16)> {
        let rows = |count: usize| u16::try_from(count.max(1)).unwrap_or(u16::MAX);
        let steps = rows(self.hub.steps.len());
        let check = self.check_rows(usize::from(self.panels.inner_width(area)), theme).len();
        let switcher = if self.hub.live.len() > 1 { self.hub.live.len().min(4) + 1 } else { 0 };
        let live_hero = rows((switcher + 4 + self.hub.steps.len()).max(8));
        vec![
            (PANEL_LIVE, live_hero),
            (PANEL_STEPS, steps),
            (PANEL_RUNS, rows(self.hub.runs.len())),
            (PANEL_LIBRARY, rows(self.library.entries().len() + 1)),
            (PANEL_MODELS, steps),
            (PANEL_CHECK, rows(check)),
        ]
    }

    /// Home: the panels that are on share `area`, each by what it has to show.
    fn render_library(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let dim = Style::default().fg(theme.gray);
        let wants = self.panel_wants(area, theme);
        let layout = self.panels.layout_weighted(area, &wants);
        if layout.shown.is_empty() {
            let text = if layout.hidden > 0 {
                "The window is too small to show the panels."
            } else {
                "Every panel is off."
            };
            put(buf, area.x, area.y, area.width, text, dim);
            return;
        }
        for &(index, rect) in &layout.shown {
            let focused = index == self.focus;
            let title = self.panel_title(index);
            let inner = panels::frame(buf, rect, HOME_PANELS[index].key, &title, focused, theme);
            if inner.width == 0 || inner.height == 0 {
                continue;
            }
            match index {
                PANEL_LIVE => self.render_live_panel(buf, inner, theme, focused),
                PANEL_STEPS => self.render_steps_panel(buf, inner, theme),
                PANEL_RUNS => self.render_runs_panel(buf, inner, theme, focused),
                PANEL_LIBRARY => self.render_library_panel(buf, inner, theme, focused),
                PANEL_MODELS => self.render_models_panel(buf, inner, theme),
                _ => self.render_check_panel(buf, inner, theme),
            }
        }
        if layout.hidden > 0 {
            let text = format!(
                "Not shown, the window is too short: {}",
                self.panels.hidden_labels(&layout).join(", ")
            );
            put(buf, area.x + 1, area.y + area.height - 1, area.width - 1, &text, dim);
        }
    }

    fn run_name_width(&self, width: u16) -> usize {
        column_width(self.hub.runs.iter().map(run_name), 12, 30)
            .min((width as usize).saturating_sub(4))
    }

    /// Hero panel: the active or latest run with prominent status, actionable callout, and inline
    /// step timeline (with agent/model metadata). When multiple runs are live simultaneously,
    /// renders a compact switcher at the top so ↑/↓ picks which run's steps are shown below.
    fn render_live_panel(&self, buf: &mut Buffer, area: Rect, theme: &Theme, focused: bool) {
        let dim = Style::default().fg(theme.gray);
        if self.hub.live.is_empty() {
            put(
                buf,
                area.x,
                area.y,
                area.width,
                "No runs yet. Press Tab to pick a workflow and run it.",
                dim,
            );
            return;
        }
        let end_y = area.y + area.height;
        let mut y = area.y;

        // If more than one run is live, show a compact switcher strip at the top.
        if self.hub.live.len() > 1 && area.height >= 6 {
            let max_switch = self.hub.live.len().min(4).min(usize::from(area.height.saturating_sub(4)));
            let first = (self.hub.live_selected + 1).saturating_sub(max_switch);
            let name_w = self.run_name_width(area.width);
            let runs = self.hub.live.iter().filter_map(|&index| self.hub.runs.get(index));
            for (offset, (index, run)) in runs.enumerate().skip(first).take(max_switch).enumerate() {
                let place = match (&run.waiting_on, &run.current_node) {
                    (Some(waiting), _) => format!("waits on {waiting}"),
                    (None, Some(node)) => node.clone(),
                    (None, None) => String::new(),
                };
                let look = RowLook { selected: index == self.hub.live_selected, focused, name_w };
                run_row(buf, area, y + offset as u16, run, &place, look, theme);
            }
            y += max_switch as u16;
            if y < end_y {
                let rule = "─".repeat(usize::from(area.width));
                put(buf, area.x, y, area.width, &rule, Style::default().fg(theme.panel_border_fg()));
                y += 1;
            }
        }

        let Some(run) = self.live_run() else {
            return;
        };
        if y >= end_y {
            return;
        }

        // Row 1: Hero run name + vivid status badge + date.
        let (badge_label, badge_color) = match run.status {
            bundle::RunStatus::Running => (" ● RUNNING ", theme.accent_running),
            bundle::RunStatus::Waiting => (" ◉ WAITING ", theme.warning),
            bundle::RunStatus::Completed => (" ✓ PASSED ", theme.accent_success),
            bundle::RunStatus::Failed => (" ✗ FAILED ", theme.accent_error),
            bundle::RunStatus::TimedOut => (" ✗ TIMED OUT ", theme.accent_error),
            bundle::RunStatus::Unknown => (" · UNKNOWN ", theme.gray),
        };
        let date = workflow_library::short_date(run.started_ms);
        let title_text = run_name(run);
        let badge_w = badge_label.width();
        let date_w = date.width();
        let max_name = usize::from(area.width).saturating_sub(badge_w + date_w + 5);
        let marker = if focused && self.hub.live.len() == 1 { "▸ " } else { "" };
        let hero_name = format!("{marker}{}", truncate_str(title_text, max_name));
        let name_style = Style::default()
            .fg(theme.text_primary)
            .add_modifier(Modifier::BOLD);
        put(buf, area.x, y, area.width, &hero_name, name_style);
        let badge_at = hero_name.width() + 2;
        let badge_style = Style::default()
            .fg(badge_color)
            .bg(theme.bg_highlight)
            .add_modifier(Modifier::BOLD);
        put_at(buf, area, y, badge_at, badge_label, badge_style);
        if usize::from(area.width) > date_w + badge_at + badge_w + 1 {
            put_at(buf, area, y, usize::from(area.width) - date_w, &date, dim);
        }
        y += 1;

        // Row 2: Actionable callout line (gate, failure, active node, or inspect hint).
        if y < end_y {
            let (callout, callout_style) = match run.status {
                bundle::RunStatus::Waiting => {
                    let gate = run
                        .waiting_on
                        .as_deref()
                        .or(run.current_node.as_deref())
                        .unwrap_or("gate");
                    (
                        format!("Waiting on {gate} · Enter to open and decide"),
                        Style::default().fg(theme.warning).add_modifier(Modifier::BOLD),
                    )
                }
                bundle::RunStatus::Failed => {
                    let failed_node = self
                        .hub
                        .steps
                        .iter()
                        .rev()
                        .find(|s| s.mark == StepMark::Failed)
                        .map(|s| s.id.as_str())
                        .or(run.current_node.as_deref());
                    let msg = match failed_node {
                        Some(node) => format!("Failed at {node} · Enter to inspect"),
                        None => "Run failed · Enter to inspect".to_string(),
                    };
                    (msg, Style::default().fg(theme.accent_error))
                }
                bundle::RunStatus::Running => {
                    let node = run.current_node.as_deref().unwrap_or("step");
                    (
                        format!("Running {node} · Enter to follow live"),
                        Style::default().fg(theme.accent_running),
                    )
                }
                bundle::RunStatus::Completed => (
                    "Completed · Enter to inspect · Tab for workflows".to_string(),
                    dim,
                ),
                bundle::RunStatus::TimedOut => (
                    "Timed out · Enter to inspect".to_string(),
                    Style::default().fg(theme.accent_error),
                ),
                bundle::RunStatus::Unknown => ("Enter to inspect run".to_string(), dim),
            };
            put(buf, area.x, y, area.width, &callout, callout_style);
            y += 1;
        }

        // Row 3: Subtle divider before inline steps.
        if y < end_y && !self.hub.steps.is_empty() {
            let rule = "─".repeat(usize::from(area.width));
            put(buf, area.x, y, area.width, &rule, Style::default().fg(theme.panel_border_fg()));
            y += 1;
        }

        // Remaining rows: Inline steps timeline (status glyph + id + outcome + dim agent/model).
        if y >= end_y {
            return;
        }
        let steps_area = Rect::new(area.x, y, area.width, end_y - y);
        self.render_steps_panel(buf, steps_area, theme);
    }

    /// One row per run, newest first.
    fn render_runs_panel(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme, focused: bool) {
        if self.hub.runs.is_empty() {
            put(buf, area.x, area.y, area.width, "No runs yet.", Style::default().fg(theme.gray));
            return;
        }
        let rows = area.height as usize;
        let selected = self.hub.runs_selected;
        let mut scroll = self.hub.runs_scroll;
        if selected < scroll {
            scroll = selected;
        } else if selected >= scroll + rows {
            scroll = selected + 1 - rows;
        }
        scroll = scroll.min(self.hub.runs.len().saturating_sub(rows));
        self.hub.runs_scroll = scroll;
        panels::more(buf, area, scroll, self.hub.runs.len(), theme);
        let name_w = self.run_name_width(area.width);
        for (offset, (index, run)) in
            self.hub.runs.iter().enumerate().skip(scroll).take(rows).enumerate()
        {
            let look = RowLook { selected: index == selected, focused, name_w };
            run_row(buf, area, area.y + offset as u16, run, "", look, theme);
        }
    }

    /// First step row to draw so the step the run is on stays in view.
    fn steps_window(&self, rows: usize) -> usize {
        let steps = &self.hub.steps;
        let current = steps
            .iter()
            .position(|step| matches!(step.mark, StepMark::Running | StepMark::Waiting))
            .or_else(|| steps.iter().rposition(|step| step.mark != StepMark::Pending))
            .unwrap_or(0);
        (current + 1).saturating_sub(rows)
    }

    /// The steps of the live or latest run, each with its mark, status, and agent/model when room allows.
    fn render_steps_panel(&self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let dim = Style::default().fg(theme.gray);
        if self.hub.steps.is_empty() {
            put(buf, area.x, area.y, area.width, "No steps to show.", dim);
            return;
        }
        let rows = area.height as usize;
        let id_w = column_width(self.hub.steps.iter().map(|step| step.id.as_str()), 8, 24);
        let first = self.steps_window(rows);
        panels::more(buf, area, first, self.hub.steps.len(), theme);
        for (offset, step) in self.hub.steps.iter().skip(first).take(rows).enumerate() {
            let y = area.y + offset as u16;
            let (glyph, color) = match step.mark {
                StepMark::Pending => ("·", theme.gray),
                StepMark::Running => ("▶", theme.accent_running),
                StepMark::Waiting => ("◉", theme.warning),
                StepMark::Done => ("✓", theme.accent_success),
                StepMark::Failed => ("✗", theme.accent_error),
                StepMark::Other => ("•", theme.text_secondary),
            };
            let name = match step.mark {
                StepMark::Pending => dim,
                StepMark::Running | StepMark::Waiting | StepMark::Failed => Style::default()
                    .fg(theme.text_primary)
                    .add_modifier(Modifier::BOLD),
                _ => Style::default().fg(theme.text_primary),
            };
            put(buf, area.x, y, area.width, glyph, Style::default().fg(color));
            put_at(buf, area, y, 2, &truncate_str(&step.id, id_w), name);
            let word_at = 2 + id_w + 2;
            put_at(buf, area, y, word_at, &step.word, Style::default().fg(color));
            let meta_at = word_at + 9;
            if usize::from(area.width) > meta_at + 6 {
                let meta = match (&step.harness, &step.model) {
                    (Some(h), Some(m)) => format!("{h} · {m}"),
                    (Some(h), None) => h.clone(),
                    (None, Some(m)) => m.clone(),
                    (None, None) => String::new(),
                };
                if !meta.is_empty() {
                    let avail = usize::from(area.width).saturating_sub(meta_at);
                    put_at(buf, area, y, meta_at, &truncate_str(&meta, avail), dim);
                }
            }
        }
    }

    /// The harness and model of each step of the live or latest run.
    /// It follows the step the run is on until it is scrolled.
    fn render_models_panel(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let dim = Style::default().fg(theme.gray);
        let text = Style::default().fg(theme.text_primary);
        if self.hub.steps.is_empty() {
            put(buf, area.x, area.y, area.width, "No steps to show.", dim);
            return;
        }
        let rows = area.height as usize;
        let steps = &self.hub.steps;
        let id_w = column_width(steps.iter().map(|step| step.id.as_str()), 8, 24);
        let harness_w =
            column_width(steps.iter().map(|step| step.harness.as_deref().unwrap_or("")), 7, 20);
        let first = match self.hub.models_scroll {
            Some(at) => at.min(steps.len().saturating_sub(rows)),
            None => self.steps_window(rows),
        };
        if self.hub.models_scroll.is_some() {
            self.hub.models_scroll = Some(first);
        }
        self.hub.models_first = first;
        panels::more(buf, area, first, steps.len(), theme);
        for (offset, step) in steps.iter().skip(first).take(rows).enumerate() {
            let y = area.y + offset as u16;
            put(buf, area.x, y, area.width, &truncate_str(&step.id, id_w), text);
            let cells = [
                (id_w + 2, harness_w, step.harness.as_deref()),
                (id_w + 2 + harness_w + 2, usize::from(area.width), step.model.as_deref()),
            ];
            for (at, width, value) in cells {
                match value {
                    Some(value) => put_at(buf, area, y, at, &truncate_str(value, width), text),
                    None => put_at(buf, area, y, at, "–", dim),
                }
            }
        }
    }

    /// What the check says about the highlighted workflow, as the rows of a panel `width`
    /// columns wide: heading, text, colour of the text. Long text wraps at words under its
    /// heading.
    fn check_rows(&self, width: usize, theme: &Theme) -> Vec<(&'static str, String, Style)> {
        self.check_rows_for(width, theme, false)
    }

    /// `check_rows`, with long lists cut to a count when `short`. In a narrow panel a heading
    /// has its own row: its text is on that row after it when short, else on the rows under it.
    fn check_rows_for(
        &self,
        width: usize,
        theme: &Theme,
        short: bool,
    ) -> Vec<(&'static str, String, Style)> {
        let dim = Style::default().fg(theme.gray);
        let Some(entry) = self.library.selected_entry() else {
            return vec![("", "No workflow is highlighted.".to_string(), dim)];
        };
        let lines = match self.hub.checks.get(&entry.path) {
            None if self.hub.live_checks => vec![("", "Checking…".to_string(), dim)],
            None => vec![("", "Not checked.".to_string(), dim)],
            Some((_, CheckState::Unavailable(reason))) => vec![(
                "",
                format!("Could not check: {reason}"),
                Style::default().fg(theme.warning),
            )],
            Some((_, CheckState::Done(report))) => check_lines(report, theme),
        };
        let lines = if short { short_check(lines, dim) } else { lines };
        // A lone message has no heading column.
        let alone = lines.len() == 1 && lines[0].0.is_empty();
        if !alone && width < CHECK_STACK_BELOW {
            return stacked_check(lines, width);
        }
        let room = if alone { width } else { width.saturating_sub(CHECK_HEAD_W) }.max(1);
        let mut rows = Vec::new();
        for (head, body, style) in lines {
            for (index, part) in workflow_check::wrap_words(&body, room).into_iter().enumerate() {
                rows.push((if index == 0 { head } else { "" }, part, style));
            }
        }
        rows
    }

    /// What the check says about the highlighted workflow.
    fn render_check_panel(&mut self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let width = area.width as usize;
        let visible = area.height as usize;
        let mut rows = self.check_rows(width, theme);
        // Too many rows for the panel: long lists of steps become a count, and the rest scrolls.
        if rows.len() > visible {
            rows = self.check_rows_for(width, theme, true);
        }
        let headless = rows.iter().all(|(head, ..)| head.is_empty());
        let stacked = !headless && width < CHECK_STACK_BELOW;
        let head_style = Style::default().fg(theme.text_secondary);
        let first = self.hub.check_scroll.min(rows.len().saturating_sub(visible));
        self.hub.check_scroll = first;
        for (offset, (head, body, style)) in rows.iter().skip(first).take(visible).enumerate() {
            let y = area.y + offset as u16;
            if headless {
                put(buf, area.x, y, area.width, body, *style);
                continue;
            }
            put(buf, area.x, y, area.width, head, head_style);
            let at = if !stacked {
                CHECK_HEAD_W
            } else if head.is_empty() {
                2
            } else {
                head.width() + 2
            };
            put_at(buf, area, y, at, body, *style);
        }
        panels::more(buf, area, first, rows.len(), theme);
    }

    /// Every workflow file, never-run ones included, with the repository it is in. The selected
    /// row has the `▸` marker and the selection background only while this list is in focus.
    fn render_library_panel(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        theme: &Theme,
        focused: bool,
    ) {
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
        // The list starts under the filter row when there is one.
        let list = Rect::new(area.x, y, area.width, end - y);
        panels::more(buf, list, self.library_scroll, self.library.visible_len(), theme);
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
            let lit = is_selected && focused;
            // Only the list in focus shows where the arrows act, as the run lists do.
            let marker = if lit { "▸" } else { " " };
            let row = format!(" {marker} {:<name_w$}", truncate_str(&entry.name, name_w));
            let mut style = text;
            if lit {
                style = style.bg(theme.bg_highlight).add_modifier(Modifier::BOLD);
            }
            let row_y = y + (index - self.library_scroll) as u16;
            put_row(buf, area.x, row_y, area.width, &row, style);

            let mut result_style = library_result_style(entry.last_status, theme);
            let mut date_style = dim;
            if lit {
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
            // Where the file is: `project`, `global`, or the repository's folder name.
            let source_offset = date_offset + 8;
            if source_offset < area.width as usize {
                put(
                    buf,
                    area.x + source_offset as u16,
                    row_y,
                    area.width - source_offset as u16,
                    &entry.source,
                    date_style,
                );
            }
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
        // The shared panel look: the frame names the screen, and the keys are in the footer.
        let title = editor.panel_title();
        let inner = panels::frame(buf, area, 'r', &title, true, theme);
        if inner.width == 0 || inner.height == 0 {
            return;
        }
        editor.render(inner, buf, &styles);
    }

    /// The moment between a launch and the run's first record; the run screen opens after it.
    fn render_starting(&self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let text = if self.awaiting {
            "Starting the run… Esc leaves this view; the run keeps going."
        } else {
            "No run here. Esc goes back."
        };
        put(buf, area.x, area.y, area.width, text, Style::default().fg(theme.gray));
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
    fn home_enter_bench_popup_change_call_limit_is_saved_to_the_file() {
        let sandbox = Sandbox::new(&["alpha"]);
        let file = sandbox
            .root
            .join("proj/.pi/workflows/alpha.workflow.ts");
        let before = std::fs::read_to_string(&file).unwrap();
        assert!(!before.contains("maxToolCalls"));
        let mut state = sandbox.open();
        // The library panel starts off; turning it on puts the focus on it.
        press(&mut state, KeyCode::Char('4'));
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

    fn screen(state: &mut WorkbenchState) -> String {
        let area = Rect::new(0, 0, 100, 30);
        let mut buf = Buffer::empty(area);
        render_workbench_modal(&mut buf, area, state, false);
        (0..area.height)
            .map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n")
            .collect()
    }

    #[test]
    fn launch_needs_the_review_enter_and_follows_the_run() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        open_workflow(&mut state);
        // Opening Configure launches nothing.
        assert_eq!(press(&mut state, KeyCode::Char('r')), Out::Changed);
        assert!(matches!(state.route(), Route::Configure { .. }));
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
        // Esc from the live view returns to the workflow's screen and does not launch or cancel
        // anything.
        assert_eq!(press(&mut state, KeyCode::Esc), Out::Changed);
        assert!(matches!(state.route(), Route::Bench { .. }));
    }

    #[test]
    fn json_input_is_reviewed_then_passed_unchanged() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        open_workflow(&mut state);
        press(&mut state, KeyCode::Char('r'));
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
        open_workflow(&mut state);
        press(&mut state, KeyCode::Char('r'));
        press(&mut state, KeyCode::Char('e'));
        state.handle_key(&KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        state.handle_paste("{\"a\": 1}");
        state.handle_key(&KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        press(&mut state, KeyCode::Esc);
        assert!(matches!(state.route(), Route::Bench { .. }));
        press(&mut state, KeyCode::Char('r'));
        assert_eq!(
            state.config.as_ref().unwrap().input().get("a"),
            Some(&Value::from(1))
        );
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
    fn failed_launch_returns_to_the_workflow_with_a_notice() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        open_workflow(&mut state);
        press(&mut state, KeyCode::Char('r'));
        press(&mut state, KeyCode::Enter);
        state.accept_launch(Err("PIW unavailable".to_string()));
        assert!(!state.awaiting);
        assert_eq!(state.notice.as_deref(), Some("PIW unavailable"));
        assert!(matches!(state.route(), Route::Bench { .. }));
        assert!(state.notice.is_some());
    }

    fn run_summary(name: &str, status: bundle::RunStatus, started_ms: i64) -> bundle::RunSummary {
        bundle::RunSummary {
            run_id: format!("run-{name}"),
            dir: PathBuf::from(format!("/nowhere/runs/{name}")),
            flow_name: name.to_string(),
            title: name.to_string(),
            status,
            started_ms,
            updated_ms: started_ms,
            finished_ms: None,
            current_node: None,
            waiting_on: None,
            status_detail: None,
            error: None,
        }
    }

    fn step_row(id: &str, mark: StepMark, word: &str, settings: Option<(&str, &str)>) -> StepRow {
        StepRow {
            id: id.to_string(),
            mark,
            word: word.to_string(),
            harness: settings.map(|(harness, _)| harness.to_string()),
            model: settings.map(|(_, model)| model.to_string()),
        }
    }

    #[test]
    fn home_opens_on_the_panels_and_a_number_key_switches_one() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let text = screen(&mut state);
        assert!(text.contains("Live / latest run"), "{text}");
        assert!(text.contains("Steps"), "{text}");
        assert!(text.contains("Past runs"), "{text}");
        assert!(!text.contains("Workflow library"), "{text}");

        press(&mut state, KeyCode::Char('4'));
        let text = screen(&mut state);
        assert!(text.contains("Workflow library"), "{text}");
        assert!(text.contains("alpha"), "{text}");
        assert!(text.contains("never run"), "{text}");

        press(&mut state, KeyCode::Char('2'));
        let text = screen(&mut state);
        assert!(!text.contains("Steps"), "{text}");
    }

    #[test]
    fn the_panels_left_on_take_up_the_space() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let area = Rect::new(0, 0, 80, 24);
        let three: u16 = state.panels.layout(area).shown.iter().map(|(_, r)| r.height).sum();
        press(&mut state, KeyCode::Char('2'));
        let two = state.panels.layout(area).shown;
        assert_eq!(two.len(), 2);
        assert_eq!(three, 24);
        assert_eq!(two.iter().map(|(_, r)| r.height).sum::<u16>(), 24);
    }

    #[test]
    fn c_opens_a_popup_that_stays_open_while_things_change() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('c'));
        let text = screen(&mut state);
        assert!(text.contains("Panels"), "{text}");
        assert!(text.contains("Theme"), "{text}");
        assert!(text.contains("Workflow check (6)"), "{text}");

        // The theme row hands the pager a theme to keep, and the popup stays.
        assert!(matches!(press(&mut state, KeyCode::Enter), Out::SetTheme(_)));
        assert!(state.panels.popup_open());
        // The next row is the first panel.
        press(&mut state, KeyCode::Down);
        press(&mut state, KeyCode::Char(' '));
        assert!(!state.panels.is_on(PANEL_LIVE));
        assert!(state.panels.popup_open());
        assert_eq!(state.shortcut_labels(), vec!["Space change", "Esc close"]);

        press(&mut state, KeyCode::Esc);
        assert!(!state.panels.popup_open());
        assert_eq!(state.route(), Route::Library);
    }

    #[test]
    fn the_same_panels_are_on_after_starting_again() {
        let sandbox = Sandbox::new(&["alpha"]);
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("hub-panels");
        let mut state = sandbox.open();
        state.panels.remember_in(Some(store.clone()));
        press(&mut state, KeyCode::Char('4'));
        press(&mut state, KeyCode::Char('1'));

        let mut again = sandbox.open();
        again.panels.remember_in(Some(store));
        assert!(again.panels.is_on(PANEL_LIBRARY));
        assert!(!again.panels.is_on(PANEL_LIVE));
        assert!(again.panels.is_on(PANEL_STEPS));
    }

    #[test]
    fn started_from_the_home_folder_every_repository_is_listed() {
        let sandbox = Sandbox::new(&["alpha"]);
        let home = sandbox.root.join("home");
        for (repo, name) in [("other", "beta"), ("other", "alpha"), ("third", "gamma")] {
            let dir = home.join("repos").join(repo).join(".pi").join("workflows");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("{name}.workflow.ts")), "// x\n").unwrap();
        }
        let mut state = WorkbenchState::open_with(home.clone(), home, None);
        let found: Vec<(&str, &str)> = state
            .library
            .entries()
            .iter()
            .map(|entry| (entry.name.as_str(), entry.source.as_str()))
            .collect();
        assert_eq!(found, vec![("alpha", "other"), ("beta", "other"), ("gamma", "third")]);

        press(&mut state, KeyCode::Char('4'));
        let text = screen(&mut state);
        assert!(text.contains("gamma"), "{text}");
        assert!(text.contains("third"), "{text}");
    }

    #[test]
    fn a_workflow_that_ran_from_a_file_that_moved_does_not_say_never_run() {
        let sandbox = Sandbox::new(&["alpha", "watch-slice"]);
        let mut state = sandbox.open();
        let entries = state.library.entries().to_vec();
        // The run's own record of its workflow file leads nowhere.
        state.take_runs(
            entries,
            vec![run_summary("watch-slice", bundle::RunStatus::Completed, DEC_10_NOON_MS)],
        );
        let result = |state: &WorkbenchState, name: &str| {
            state
                .library
                .entries()
                .iter()
                .find(|entry| entry.name == name)
                .map(HomeEntry::last_result_label)
        };
        assert_eq!(result(&state, "watch-slice"), Some("passed"));
        assert_eq!(result(&state, "alpha"), Some("never run"));

        for key in ['1', '2', '3', '4'] {
            press(&mut state, KeyCode::Char(key));
        }
        let text = screen(&mut state);
        assert!(text.contains("watch-slice"), "{text}");
        assert!(text.contains("passed"), "{text}");
    }

    #[test]
    fn at_80_by_24_home_is_panels_to_the_edge_and_one_row_of_keys() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let area = Rect::new(0, 0, 80, 24);
        let rows = |state: &mut WorkbenchState| -> Vec<String> {
            let mut buf = Buffer::empty(area);
            render_workbench_modal(&mut buf, area, state, false);
            (0..24)
                .map(|y| (0..80).map(|x| buf[(x, y)].symbol()).collect::<String>())
                .collect()
        };
        let drawn = rows(&mut state);
        // No frame around the panels: the first panel's own corner is the screen's corner.
        assert!(drawn[0].starts_with('╭'), "{}", drawn[0]);
        assert!(drawn[0].contains("Live / latest run"), "{}", drawn[0]);
        assert!(!drawn.iter().any(|row| row.contains("Workflows")), "{drawn:?}");
        // The panels reach down to the notice row, and the keys take the last row only.
        assert!(drawn[21].starts_with('╰'), "{}", drawn[21]);
        assert!(drawn[22].trim().is_empty(), "{}", drawn[22]);
        assert!(drawn[23].contains("1-6 panels") && drawn[23].contains("g menu"), "{}", drawn[23]);

        // All six panels fit; none is left out.
        for key in ['4', '5', '6'] {
            press(&mut state, KeyCode::Char(key));
        }
        let text = rows(&mut state).join("\n");
        for title in ["Past runs", "Workflow library", "Models + harnesses", "Workflow check"] {
            assert!(text.contains(title), "{title}:\n{text}");
        }
        assert!(!text.contains("Not shown"), "{text}");
        assert!(!text.contains("more panels are on"), "{text}");
    }

    #[test]
    fn a_panel_with_one_row_leaves_the_space_to_the_steps() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        state.hub.subject_name = "watch-slice".to_string();
        state.hub.steps = (0..17)
            .map(|n| step_row(&format!("step-{n}"), StepMark::Pending, "", None))
            .collect();
        let area = Rect::new(0, 0, 80, 22);
        let wants = state.panel_wants(area, &Theme::current());
        let layout = state.panels.layout_weighted(area, &wants);
        let height = |panel: usize| {
            layout.shown.iter().find(|(index, _)| *index == panel).map(|(_, rect)| rect.height)
        };
        // No runs: the live and past-runs panels have one line each.
        assert_eq!(height(PANEL_LIVE), Some(3));
        assert_eq!(height(PANEL_RUNS), Some(3));
        assert_eq!(height(PANEL_STEPS), Some(16));
    }

    #[test]
    fn past_runs_and_the_latest_run_show_real_results() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        state.set_runs(vec![
            run_summary("watch-slice", bundle::RunStatus::Completed, DEC_10_NOON_MS),
            run_summary("land-hub", bundle::RunStatus::Failed, DEC_10_NOON_MS - 86_400_000),
        ]);
        let text = screen(&mut state);
        assert!(text.contains("Latest run"), "{text}");
        assert!(text.contains("watch-slice"), "{text}");
        assert!(text.contains("passed"), "{text}");
        assert!(text.contains("land-hub"), "{text}");
        assert!(text.contains("failed"), "{text}");
        assert!(text.contains(&short_date(DEC_10_NOON_MS)), "{text}");
        assert!(state.can_open());
    }

    #[test]
    fn enter_on_a_run_that_cannot_be_read_says_so_and_stays_on_its_row() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        state.set_runs(vec![
            run_summary("watch-slice", bundle::RunStatus::Completed, DEC_10_NOON_MS),
            run_summary("land-hub", bundle::RunStatus::Failed, DEC_10_NOON_MS - 86_400_000),
        ]);
        state.focus = PANEL_RUNS;
        press(&mut state, KeyCode::Down);
        assert_eq!(state.hub.runs_selected, 1);
        press(&mut state, KeyCode::Enter);
        assert!(state.inspector.is_none());
        assert_eq!(state.route(), Route::Library);
        assert_eq!(state.focus, PANEL_RUNS);
        assert_eq!(state.hub.runs_selected, 1);
        assert!(
            state.notice.as_deref().is_some_and(|notice| notice.contains("cannot open run")),
            "{:?}",
            state.notice
        );
    }

    #[test]
    fn the_hubs_old_live_run_screen_never_appears() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        state.set_runs(Vec::new());
        press(&mut state, KeyCode::Char('l'));
        assert_eq!(state.route(), Route::Library);
        assert_eq!(state.notice.as_deref(), Some("no runs yet"));

        // The latest run and a launched run go to the run screen or nowhere.
        state.set_runs(vec![run_summary(
            "watch-slice",
            bundle::RunStatus::Completed,
            DEC_10_NOON_MS,
        )]);
        press(&mut state, KeyCode::Char('l'));
        assert_eq!(state.route(), Route::Library);
        assert!(state.inspector.is_none());
        assert!(!state.focus_run(Path::new("/nowhere/runs/watch-slice")));
        assert_eq!(state.route(), Route::Library);
        let text = screen(&mut state);
        assert!(!text.contains("live run"), "{text}");
    }

    #[test]
    fn while_a_run_starts_only_esc_does_anything() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        open_workflow(&mut state);
        press(&mut state, KeyCode::Char('r'));
        press(&mut state, KeyCode::Enter);
        let starting = Route::LiveRun { run_id: PENDING_RUN.into() };
        assert_eq!(state.route(), starting);
        press(&mut state, KeyCode::Char('j'));
        press(&mut state, KeyCode::Char('g'));
        assert!(state.menu.is_none());
        assert_eq!(state.route(), starting);
        assert_eq!(state.shortcut_labels(), vec!["Esc back"]);
        let text = screen(&mut state);
        assert!(text.contains("Starting the run"), "{text}");

        // A launched run that cannot be read: back on the workflow, with the reason.
        state.accept_launch(Ok(PathBuf::from("/nowhere/runs/alpha")));
        assert!(matches!(state.route(), Route::Bench { .. }));
        assert!(state.inspector.is_none());
        assert!(
            state.notice.as_deref().is_some_and(|notice| notice.contains("cannot open run")),
            "{:?}",
            state.notice
        );
    }

    #[test]
    fn a_run_in_progress_is_shown_as_live() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let mut waiting = run_summary("land-hub", bundle::RunStatus::Waiting, now_ms());
        waiting.waiting_on = Some("decide".to_string());
        state.set_runs(vec![
            run_summary("watch-slice", bundle::RunStatus::Completed, DEC_10_NOON_MS + 1),
            waiting,
        ]);
        assert_eq!(state.live_run().map(|run| run.flow_name.as_str()), Some("land-hub"));
        let text = screen(&mut state);
        assert!(text.contains("Live"), "{text}");
        assert!(text.contains("waits on"), "{text}");
    }

    #[test]
    fn the_steps_and_models_panels_show_each_step_of_the_run() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        state.hub.subject_name = "watch-slice".to_string();
        state.hub.steps = vec![
            step_row("scout", StepMark::Done, "ok", Some(("claude", "sonnet"))),
            step_row("build", StepMark::Running, "running", Some(("pi", "grok-4.7"))),
            step_row("land", StepMark::Pending, "", None),
        ];
        let text = screen(&mut state);
        assert!(text.contains("Steps · watch-slice"), "{text}");
        assert!(text.contains("✓ scout"), "{text}");
        assert!(text.contains("▶ build"), "{text}");
        assert!(text.contains("· land"), "{text}");

        press(&mut state, KeyCode::Char('1'));
        press(&mut state, KeyCode::Char('3'));
        press(&mut state, KeyCode::Char('5'));
        let text = screen(&mut state);
        assert!(text.contains("Models + harnesses · watch-slice"), "{text}");
        assert!(text.contains("claude"), "{text}");
        assert!(text.contains("sonnet"), "{text}");
        assert!(text.contains("grok-4.7"), "{text}");
        // A step with nothing recorded keeps its row.
        assert!(text.contains("–"), "{text}");
    }

    #[test]
    fn the_check_panel_says_what_the_report_says_never_just_no_blockers() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let report = workflow_check::parse_check_report(
            r#"{"nodeCount":4,"findings":[
                {"severity":"info","code":"untested-node","nodeId":"land","message":"no test covers this step"},
                {"severity":"warn","code":"unreachable","nodeId":"old","message":"never reached"}
            ],
            "gates":[{"nodeId":"decide","kind":"humanDecision","choices":["approve","reject"],"hasTimeout":true}],
            "agents":[
                {"nodeId":"scout","allowedTools":["Read","Grep"],"handlesFailure":true},
                {"nodeId":"build","allowedTools":["Read","Edit"],"handlesFailure":false}
            ],
            "effects":[{"nodeId":"land","actionKind":"shell","handlesFailure":true}],
            "enforcement":{"retryLoops":[{"nodes":["build","verify"],"hasExit":true}]},
            "paths":{"completionPaths":[{"steps":[{"nodeId":"scout"}],"gates":["decide"]}]}}"#,
        )
        .unwrap();
        let path = state.library.selected_entry().unwrap().path.clone();
        state.hub.checks.insert(path, (None, CheckState::Done(report)));
        for key in ['1', '2', '3', '6'] {
            press(&mut state, KeyCode::Char(key));
        }
        let text = screen(&mut state);
        assert!(text.contains("Workflow check · alpha"), "{text}");
        assert!(text.contains("Asks first"), "{text}");
        assert!(text.contains("Only at decide, where you pick approve / reject"), "{text}");
        assert!(text.contains("Changes"), "{text}");
        assert!(text.contains("Can edit files: build"), "{text}");
        assert!(text.contains("Runs code: land (shell)"), "{text}");
        assert!(text.contains("Retries"), "{text}");
        assert!(text.contains("build \u{2192} verify can run again"), "{text}");
        assert!(text.contains("On a step error"), "{text}");
        assert!(text.contains("1 step stops the run on error: build"), "{text}");
        assert!(text.contains("Untested"), "{text}");
        assert!(text.contains("land: no test covers this step"), "{text}");
        assert!(text.contains("Problems"), "{text}");
        assert!(text.contains("old: never reached"), "{text}");
        for raw in ["no blockers", "not in the check", "handlesFailure", "gates:", "more lines"] {
            assert!(!text.contains(raw), "{raw}:\n{text}");
        }
    }

    #[test]
    fn the_check_panel_answers_for_a_read_only_workflow_with_no_gates() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let report = workflow_check::parse_check_report(
            r#"{"nodeCount":3,"findings":[
                {"severity":"warn","code":"no-outcome-route","nodeId":"plan",
                 "message":"Agent \"plan\" has no $result.outcome route. A failure stops the run without a recovery step."}
            ],
            "gates":[],"effects":[],
            "agents":[
                {"nodeId":"plan","allowedTools":["Read","Grep"],"handlesFailure":false},
                {"nodeId":"status","allowedTools":["read"],"handlesFailure":false},
                {"nodeId":"report","allowedTools":["Read","Glob"],"handlesFailure":false}
            ],
            "enforcement":{"retryLoops":[]},
            "paths":{"completionPaths":[{"steps":[{"nodeId":"plan"}],"gates":[]}]}}"#,
        )
        .unwrap();
        let path = state.library.selected_entry().unwrap().path.clone();
        state.hub.checks.insert(path, (None, CheckState::Done(report)));
        for key in ['1', '2', '3', '6'] {
            press(&mut state, KeyCode::Char(key));
        }
        let text = screen(&mut state);
        assert!(text.contains("Never: no step waits for you"), "{text}");
        assert!(text.contains("Nothing: every step is read-only"), "{text}");
        assert!(text.contains("None: no step is run again"), "{text}");
        assert!(text.contains("3 steps stop the run on error: plan, status, report"), "{text}");
        assert!(text.contains("The check did not run the steps"), "{text}");
        // The warning is one whole sentence, not text cut mid-word.
        assert!(text.contains("plan: Agent \"plan\" has no $result.outcome route"), "{text}");
        assert!(!text.contains("A failure stops"), "{text}");
        for raw in ["handlesFailure", "gates:", "retryLoops", "not in the check", "no blockers"] {
            assert!(!text.contains(raw), "{raw}:\n{text}");
        }
    }

    #[test]
    fn g_opens_a_menu_of_actions_with_no_way_to_scroll_in_it() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('g'));
        assert!(state.menu.is_some());
        let text = screen(&mut state);
        assert!(!text.contains("Top"), "{text}");
        assert!(!text.contains("Bottom"), "{text}");
        assert!(text.contains("Panels and theme"), "{text}");
        assert!(text.contains("All runs"), "{text}");

        // A panel row is a setting: it switches the panel and the menu stays.
        press(&mut state, KeyCode::Char('4'));
        assert!(state.menu.is_some());
        assert!(state.panels.is_on(PANEL_LIBRARY));
    }

    #[test]
    fn live_starts_on_the_running_run_and_old_waiting_runs_stay_out_of_it() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let now = now_ms();
        let old = now - 3 * 24 * 60 * 60 * 1000;
        let mut asked = run_summary("land-hub", bundle::RunStatus::Waiting, now);
        asked.waiting_on = Some("decide".to_string());
        state.set_runs(vec![
            asked,
            run_summary("hub-tui", bundle::RunStatus::Running, now - 1_000),
            run_summary("mixed-talk", bundle::RunStatus::Waiting, old),
            run_summary("ship", bundle::RunStatus::Waiting, old - 1),
        ]);
        let live: Vec<&str> = state
            .hub
            .live
            .iter()
            .map(|&index| state.hub.runs[index].flow_name.as_str())
            .collect();
        assert_eq!(live, vec!["hub-tui", "land-hub"]);
        assert_eq!(state.live_run().map(|run| run.flow_name.as_str()), Some("hub-tui"));
        // Past runs still hold every run.
        assert_eq!(state.hub.runs.len(), 4);
        let text = screen(&mut state);
        assert!(!text.contains("Latest run"), "{text}");
        assert!(text.contains("mixed-talk"), "{text}");

        // With only old waiting runs, the newest shows as the latest run, not as live.
        state.set_runs(vec![
            run_summary("mixed-talk", bundle::RunStatus::Waiting, old),
            run_summary("ship", bundle::RunStatus::Waiting, old - 1),
        ]);
        assert_eq!(state.hub.live.len(), 1);
        assert_eq!(state.live_run().map(|run| run.flow_name.as_str()), Some("mixed-talk"));
        let text = screen(&mut state);
        assert!(text.contains("Latest run"), "{text}");
    }

    /// Whether a row that shows `word` is drawn with the selection background, at 80 columns
    /// (one column of panels).
    fn lit_row(state: &mut WorkbenchState, word: &str) -> bool {
        let area = Rect::new(0, 0, 80, 30);
        let mut buf = Buffer::empty(area);
        render_workbench_modal(&mut buf, area, state, false);
        let lit = Style::default().bg(Theme::current().bg_highlight).bg;
        (0..area.height).any(|y| {
            let line: String = (0..area.width).map(|x| buf[(x, y)].symbol()).collect();
            line.contains(word) && (0..area.width).any(|x| Some(buf[(x, y)].bg) == lit)
        })
    }

    #[test]
    fn only_the_list_in_focus_draws_its_row_with_the_selection_background() {
        let sandbox = Sandbox::new(&["alpha", "beta"]);
        let mut state = sandbox.open();
        state.set_runs(vec![run_summary("hub-tui", bundle::RunStatus::Running, now_ms())]);
        press(&mut state, KeyCode::Char('4'));
        assert_eq!(state.focus, PANEL_LIBRARY);
        assert!(lit_row(&mut state, "alpha"));
        assert!(!lit_row(&mut state, "hub-tui"));

        press(&mut state, KeyCode::Tab);
        assert_eq!(state.focus, PANEL_LIVE);
        assert!(!lit_row(&mut state, "alpha"));
        assert!(lit_row(&mut state, "hub-tui"));
        // Only the focused list draws the marker.
        let text = screen(&mut state);
        assert!(!text.contains("▸ alpha"), "{text}");
        assert_eq!(text.matches('▸').count(), 1, "{text}");
    }

    #[test]
    fn enter_after_esc_on_copy_as_opens_the_workflow_that_was_asked_about() {
        let sandbox = Sandbox::new(&["alpha", "beta"]);
        let mut state = sandbox.open();
        state.set_runs(vec![run_summary("hub-tui", bundle::RunStatus::Running, now_ms())]);
        press(&mut state, KeyCode::Char('4'));
        press(&mut state, KeyCode::Down);
        press(&mut state, KeyCode::Tab);
        assert_eq!(state.focus, PANEL_LIVE);

        press(&mut state, KeyCode::Char('d'));
        assert!(screen(&mut state).contains("Copy as: beta-copy"));
        press(&mut state, KeyCode::Esc);
        assert!(state.ask.is_none());
        assert_eq!(state.focus, PANEL_LIBRARY);
        press(&mut state, KeyCode::Enter);
        assert_eq!(state.route(), Route::Bench { workflow: "beta".into() });

        // With the library panel off, asking for a copy turns it on and puts the focus there.
        let mut state = sandbox.open();
        assert!(!state.panels.is_on(PANEL_LIBRARY));
        press(&mut state, KeyCode::Char('d'));
        assert!(state.panels.is_on(PANEL_LIBRARY));
        assert_eq!(state.focus, PANEL_LIBRARY);
    }

    #[test]
    fn tab_moves_between_the_list_panels_and_the_arrows_follow() {
        let sandbox = Sandbox::new(&["alpha", "beta"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('4'));
        assert_eq!(state.focus, PANEL_LIBRARY);
        press(&mut state, KeyCode::Down);
        assert_eq!(state.library.selected_entry().unwrap().name, "beta");
        press(&mut state, KeyCode::Tab);
        assert_eq!(state.focus, PANEL_LIVE);
        // Turning the focused panel off moves the focus to one that is on.
        press(&mut state, KeyCode::Char('1'));
        assert_eq!(state.focus, PANEL_RUNS);
    }

    fn hub_rows(state: &mut WorkbenchState, width: u16, height: u16) -> Vec<String> {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        render_workbench_modal(&mut buf, area, state, false);
        (0..height)
            .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect()
    }

    /// The check of a workflow of `steps` steps, each of which edits files and stops the run on
    /// an error.
    fn big_check(steps: usize) -> CheckReport {
        let agents: Vec<String> = (0..steps)
            .map(|n| {
                format!(
                    r#"{{"nodeId":"step-{n}","allowedTools":["Read","Edit"],"handlesFailure":false}}"#
                )
            })
            .collect();
        let json = format!(
            r#"{{"nodeCount":{steps},"findings":[],"gates":[],"effects":[],
                "agents":[{}],
                "enforcement":{{"retryLoops":[]}},
                "paths":{{"completionPaths":[{{"steps":[{{"nodeId":"step-0"}}],"gates":[]}}]}}}}"#,
            agents.join(",")
        );
        workflow_check::parse_check_report(&json).unwrap()
    }

    #[test]
    fn past_runs_longer_than_the_panel_say_which_rows_show() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        state.set_runs(
            (0..30)
                .map(|n| {
                    run_summary(
                        &format!("flow-{n:02}"),
                        bundle::RunStatus::Completed,
                        DEC_10_NOON_MS - n,
                    )
                })
                .collect(),
        );
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(text.contains(" of 30 "), "{text}");
        assert!(!text.contains("-30 of 30 "), "{text}");

        // The last run is reached, and the border says so.
        state.focus = PANEL_RUNS;
        press(&mut state, KeyCode::End);
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(text.contains("-30 of 30 "), "{text}");
        assert!(text.contains("flow-29"), "{text}");
    }

    #[test]
    fn live_runs_longer_than_the_panel_say_which_rows_show() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let now = now_ms();
        state.set_runs(
            (0..30)
                .map(|n| run_summary(&format!("flow-{n:02}"), bundle::RunStatus::Running, now - n))
                .collect(),
        );
        assert_eq!(state.hub.live.len(), 30);
        // Live alone on the screen.
        press(&mut state, KeyCode::Char('2'));
        press(&mut state, KeyCode::Char('3'));
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(text.contains(" 1-"), "{text}");
        assert!(text.contains(" of 30 "), "{text}");
        assert!(!text.contains("-30 of 30 "), "{text}");

        state.focus = PANEL_LIVE;
        press(&mut state, KeyCode::End);
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(text.contains("-30 of 30 "), "{text}");
    }

    #[test]
    fn a_library_longer_than_its_panel_says_which_rows_show_and_a_short_one_does_not() {
        let names: Vec<String> = (0..30).map(|n| format!("flow-{n:02}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let sandbox = Sandbox::new(&names);
        let mut state = sandbox.open();
        state.set_runs(Vec::new());
        press(&mut state, KeyCode::Char('4'));
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(text.contains(" of 30 "), "{text}");
        assert!(!text.contains("-30 of 30 "), "{text}");

        // The library took the focus when it was turned on.
        assert_eq!(state.focus, PANEL_LIBRARY);
        press(&mut state, KeyCode::End);
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(text.contains("-30 of 30 "), "{text}");
        assert!(text.contains("flow-29"), "{text}");

        // Every row fits: the borders stay plain.
        let sandbox = Sandbox::new(&["alpha", "beta"]);
        let mut state = sandbox.open();
        state.set_runs(Vec::new());
        press(&mut state, KeyCode::Char('4'));
        let drawn = hub_rows(&mut state, 80, 24);
        assert!(
            drawn.iter().filter(|row| row.contains('╰')).all(|row| !row.contains(" of ")),
            "{}",
            drawn.join("\n")
        );
    }

    #[test]
    fn at_80_by_24_six_panels_sit_in_two_columns_and_the_models_scroll() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        state.hub.subject_name = "loop".to_string();
        state.hub.steps = (0..17)
            .map(|n| {
                step_row(&format!("step-{n}"), StepMark::Pending, "", Some(("claude", "sonnet")))
            })
            .collect();
        for key in ['4', '5', '6'] {
            press(&mut state, KeyCode::Char(key));
        }
        let drawn = hub_rows(&mut state, 80, 24);
        // Two columns: the first row holds the top of a panel on each side.
        assert!(drawn[0].contains("Live / latest run"), "{}", drawn[0]);
        assert!(drawn[0].contains("Workflow library"), "{}", drawn[0]);
        let text = drawn.join("\n");
        assert!(!text.contains("Not shown"), "{text}");
        // The models panel shows many steps, not one.
        let models = drawn.iter().filter(|row| row.contains("sonnet")).count();
        assert!(models >= 4, "{models} rows:\n{text}");
        assert!(!text.contains("step-16"), "{text}");

        // A panel turned on takes the focus, and Tab reaches the models and the check.
        assert_eq!(state.focus, PANEL_CHECK);
        press(&mut state, KeyCode::BackTab);
        assert_eq!(state.focus, PANEL_MODELS);
        press(&mut state, KeyCode::End);
        let drawn = hub_rows(&mut state, 80, 24);
        let text = drawn.join("\n");
        assert!(
            drawn.iter().any(|row| row.contains("step-16") && row.contains("sonnet")),
            "{text}"
        );
        assert!(text.contains("of 17"), "{text}");
        press(&mut state, KeyCode::Home);
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(!text.contains("step-16"), "{text}");
        press(&mut state, KeyCode::Tab);
        assert_eq!(state.focus, PANEL_CHECK);
    }

    #[test]
    fn the_check_of_a_big_workflow_reaches_step_error_and_untested_at_80_by_24() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let path = state.library.selected_entry().unwrap().path.clone();
        state.hub.checks.insert(path, (None, CheckState::Done(big_check(17))));
        for key in ['4', '5', '6'] {
            press(&mut state, KeyCode::Char(key));
        }
        assert_eq!(state.focus, PANEL_CHECK);
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(text.contains("Workflow check · alpha"), "{text}");
        assert!(text.contains("Asks first") && text.contains("Changes"), "{text}");
        assert!(!text.contains('…'), "{text}");

        // End goes to the last of it: what a step error does and what is untested.
        press(&mut state, KeyCode::End);
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(text.contains("On a step error"), "{text}");
        assert!(text.contains("Untested"), "{text}");
        assert!(text.contains("The check did not run the steps"), "{text}");

        // Enter opens the workflow the check is about.
        press(&mut state, KeyCode::Enter);
        assert_eq!(state.route(), Route::Bench { workflow: "alpha".into() });
    }

    #[test]
    fn the_check_alone_on_a_wide_screen_names_every_step() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        let path = state.library.selected_entry().unwrap().path.clone();
        state.hub.checks.insert(path, (None, CheckState::Done(big_check(17))));
        for key in ['1', '2', '3', '6'] {
            press(&mut state, KeyCode::Char(key));
        }
        let text = hub_rows(&mut state, 173, 50).join("\n");
        for part in ["Asks first", "Changes", "Retries", "On a step error", "Untested", "step-16"] {
            assert!(text.contains(part), "{part}:\n{text}");
        }
        assert!(!text.contains("more"), "{text}");
    }

    #[test]
    fn a_long_list_of_steps_is_cut_to_names_and_a_count() {
        assert_eq!(
            short_names("6 steps stop the run on error: a, b, c, d, e, f"),
            "6 steps stop the run on error: a, b, c, d and 2 more"
        );
        // One name more than the cut is shown whole: "and 1 more" saves nothing.
        assert_eq!(short_names("Can edit files: a, b, c, d, e"), "Can edit files: a, b, c, d, e");
        assert_eq!(short_names("Never: no step waits for you"), "Never: no step waits for you");

        let plain = Style::default();
        let lines = vec![
            ("Steps", "6".to_string(), plain),
            ("Changes", "Can edit files: a, b, c, d, e, f".to_string(), plain),
            ("", "Runs code: one (shell)".to_string(), plain),
            ("", "Runs code: two (shell)".to_string(), plain),
            ("", "Runs code: three (shell)".to_string(), plain),
            ("Untested", "one: a, b, c, d, e, f, g".to_string(), plain),
        ];
        let short: Vec<(&str, String)> =
            short_check(lines, plain).into_iter().map(|(head, text, _)| (head, text)).collect();
        assert_eq!(
            short,
            vec![
                ("Steps", "6".to_string()),
                ("Changes", "Can edit files: a, b, c, d and 2 more".to_string()),
                ("", "Runs code: one (shell)".to_string()),
                ("", "and 2 more".to_string()),
                // A finding is a sentence, not a list of steps: it is kept whole.
                ("Untested", "one: a, b, c, d, e, f, g".to_string()),
            ]
        );
    }

    #[test]
    fn in_a_narrow_panel_a_heading_sits_above_its_text() {
        let plain = Style::default();
        let lines = vec![
            ("Steps", "17".to_string(), plain),
            ("On a step error", "17 steps stop the run on error: a, b, c, d and 13 more".to_string(), plain),
        ];
        let rows: Vec<(&str, String)> =
            stacked_check(lines, 36).into_iter().map(|(head, text, _)| (head, text)).collect();
        assert_eq!(rows[0], ("Steps", "17".to_string()));
        assert_eq!(rows[1], ("On a step error", String::new()));
        assert!(rows.len() >= 3, "{rows:?}");
        assert!(rows[2..].iter().all(|(head, text)| head.is_empty() && text.len() <= 34), "{rows:?}");
    }

    #[test]
    fn g_has_a_menu_while_a_run_is_starting_and_help_lists_only_that_screen() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        state.nav.push(Location::new(Route::LiveRun { run_id: PENDING_RUN.into() }));
        assert!(state.shortcut_labels().contains(&"g menu".to_string()));
        press(&mut state, KeyCode::Char('g'));
        assert!(state.menu.is_some());
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(text.contains("Back"), "{text}");
        assert!(!text.contains("Top") && !text.contains("Bottom"), "{text}");
        press(&mut state, KeyCode::Char('?'));
        assert!(state.panels.help_open());
        let text = hub_rows(&mut state, 80, 24).join("\n");
        assert!(text.contains("Starting a run"), "{text}");
        assert!(!text.contains("New workflow"), "{text}");
    }

    /// Home, the library panel, Enter: the workflow's one screen.
    fn open_workflow(state: &mut WorkbenchState) {
        press(state, KeyCode::Char('4'));
        press(state, KeyCode::Enter);
        assert!(matches!(state.route(), Route::Bench { .. }));
    }

    fn workflow_file(sandbox: &Sandbox, name: &str) -> PathBuf {
        sandbox.root.join(format!("proj/.pi/workflows/{name}.workflow.ts"))
    }

    /// A workflow file with real steps, written through the source model's own writers.
    fn write_steps(sandbox: &Sandbox, name: &str, head: &str, ids: &[&str]) -> PathBuf {
        let mut text = workflow_source::empty_workflow(name);
        let mut last: Option<&str> = None;
        for id in ids {
            text = workflow_source::add_step(&text, last, id).expect("add step");
            last = Some(*id);
        }
        let file = workflow_file(sandbox, name);
        std::fs::write(&file, format!("{head}{text}")).unwrap();
        file
    }

    fn clear_line(state: &mut WorkbenchState) {
        state.handle_key(&KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    }

    #[test]
    fn a_workflow_that_never_ran_opens_on_everything_in_it() {
        let sandbox = Sandbox::new(&["alpha"]);
        write_steps(&sandbox, "alpha", "", &["scout", "build"]);
        let mut state = sandbox.open();
        open_workflow(&mut state);
        let text = screen(&mut state);
        for part in [
            "Steps · alpha",
            "scout",
            "build",
            "Prompt · scout",
            "Describe what this step should do.",
            "Step settings · scout",
            "Model",
            "Harness",
            "claude",
            "Read",
            "Bash",
            "Call limit",
        ] {
            assert!(text.contains(part), "no {part:?} in\n{text}");
        }
        assert!(!text.contains("Recent runs"), "{text}");

        // Its recent runs show when asked for.
        press(&mut state, KeyCode::Char('4'));
        let text = screen(&mut state);
        assert!(text.contains("Recent runs"), "{text}");
        assert!(text.contains("Never run."), "{text}");
        state.bench.as_mut().unwrap().state.set_runs(vec![RunLine {
            result: Some(LastResult::Passed),
            started: short_date(DEC_10_NOON_MS),
            run_id: "run-alpha-1".to_string(),
        }]);
        let text = screen(&mut state);
        assert!(text.contains("passed"), "{text}");
        assert!(text.contains("run-alpha-1"), "{text}");
    }

    #[test]
    fn the_workflow_screen_switches_panels_as_home_does() {
        let sandbox = Sandbox::new(&["alpha"]);
        write_steps(&sandbox, "alpha", "", &["scout"]);
        let mut state = sandbox.open();
        open_workflow(&mut state);
        press(&mut state, KeyCode::Char('2'));
        let text = screen(&mut state);
        assert!(!text.contains("Prompt · scout"), "{text}");
        assert!(text.contains("Step settings · scout"), "{text}");

        press(&mut state, KeyCode::Char('c'));
        let text = screen(&mut state);
        assert!(text.contains("Panels"), "{text}");
        assert!(text.contains("Theme"), "{text}");
        assert!(text.contains("Recent runs (4)"), "{text}");
        assert_eq!(state.shortcut_labels(), vec!["Space change", "Esc close"]);
        assert!(matches!(press(&mut state, KeyCode::Enter), Out::SetTheme(_)));
        press(&mut state, KeyCode::Esc);
        assert!(matches!(state.route(), Route::Bench { .. }));

        // The menu holds the same switches, and stays open while one changes.
        press(&mut state, KeyCode::Char('g'));
        let text = screen(&mut state);
        assert!(text.contains("Duplicate this workflow"), "{text}");
        assert!(text.contains("Rename this workflow"), "{text}");
        assert!(text.contains("Design with an agent"), "{text}");
        press(&mut state, KeyCode::Char('2'));
        assert!(state.menu.is_some());
        press(&mut state, KeyCode::Esc);
        let text = screen(&mut state);
        assert!(text.contains("Prompt · scout"), "{text}");
    }

    #[test]
    fn a_copy_is_made_renamed_and_its_steps_edited_in_the_file() {
        let sandbox = Sandbox::new(&["alpha"]);
        let original = write_steps(&sandbox, "alpha", "", &["scout"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('4'));

        // Duplicate copies the file under a new name and opens the copy.
        press(&mut state, KeyCode::Char('d'));
        assert_eq!(state.shortcut_labels(), vec!["\u{21B5} copy", "Esc cancel"]);
        assert!(screen(&mut state).contains("Copy as: alpha-copy"));
        clear_line(&mut state);
        type_text(&mut state, "zz-review");
        assert_eq!(press(&mut state, KeyCode::Enter), Out::Changed);
        let copy = workflow_file(&sandbox, "zz-review");
        let text = std::fs::read_to_string(&copy).unwrap();
        assert!(text.contains("\"zz-review\""), "{text}");
        assert!(text.contains("scout: agent("), "{text}");
        assert!(std::fs::read_to_string(&original).unwrap().contains("\"alpha\""));
        assert_eq!(state.route(), Route::Bench { workflow: "zz-review".into() });

        // A name that is taken keeps the question open and writes nothing.
        press(&mut state, KeyCode::Char('R'));
        clear_line(&mut state);
        type_text(&mut state, "alpha");
        press(&mut state, KeyCode::Enter);
        assert!(state.ask.as_ref().is_some_and(|ask| ask.error.is_some()));
        assert!(copy.exists());

        // The copy can be renamed.
        clear_line(&mut state);
        type_text(&mut state, "zz-renamed");
        press(&mut state, KeyCode::Enter);
        assert!(state.ask.is_none());
        let renamed = workflow_file(&sandbox, "zz-renamed");
        assert!(!copy.exists());
        assert!(std::fs::read_to_string(&renamed).unwrap().contains("\"zz-renamed\""));
        assert_eq!(state.route(), Route::Bench { workflow: "zz-renamed".into() });
        assert!(screen(&mut state).contains("Steps · zz-renamed"));

        // A step is added and removed, and the file changes to match.
        press(&mut state, KeyCode::Char('+'));
        type_text(&mut state, "check");
        press(&mut state, KeyCode::Enter);
        assert!(std::fs::read_to_string(&renamed).unwrap().contains("check: agent("));
        press(&mut state, KeyCode::Char('-'));
        press(&mut state, KeyCode::Char('y'));
        let text = std::fs::read_to_string(&renamed).unwrap();
        assert!(!text.contains("check: agent("), "{text}");
        assert!(text.contains("scout: agent("), "{text}");

        press(&mut state, KeyCode::Esc);
        assert_eq!(state.route(), Route::Library);
    }

    #[test]
    fn a_run_asks_for_its_inputs_first_and_esc_goes_back_without_starting() {
        let sandbox = Sandbox::new(&["alpha"]);
        write_steps(&sandbox, "alpha", "// @workflow-input task! text What to do\n", &["scout"]);
        let mut state = sandbox.open();
        open_workflow(&mut state);
        assert_eq!(press(&mut state, KeyCode::Char('r')), Out::Changed);
        assert!(matches!(state.route(), Route::Configure { .. }));
        let outcome = press(&mut state, KeyCode::Esc);
        assert!(!matches!(outcome, Out::Launch { .. }), "{outcome:?}");
        assert!(matches!(state.route(), Route::Bench { .. }));
        assert!(!state.awaiting);
        assert!(state.launch.is_none());
    }

    #[test]
    fn changing_a_steps_harness_in_its_settings_is_saved_to_the_file() {
        let sandbox = Sandbox::new(&["alpha"]);
        let file = write_steps(&sandbox, "alpha", "", &["scout"]);
        let mut state = sandbox.open();
        open_workflow(&mut state);
        press(&mut state, KeyCode::Enter);
        // Harness is the row above Prompt, the last one.
        press(&mut state, KeyCode::End);
        press(&mut state, KeyCode::Up);

        press(&mut state, KeyCode::Char(' '));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(workflow_source::harnesses(&text).get("scout").is_none(), "{text}");
        let drawn = screen(&mut state);
        assert!(drawn.contains("scout · pi"), "{drawn}");

        press(&mut state, KeyCode::Char(' '));
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            workflow_source::harnesses(&text).get("scout").map(String::as_str),
            Some("claude"),
            "{text}"
        );
    }

    fn drawn_at(state: &mut WorkbenchState, width: u16, height: u16) -> String {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        render_workbench_modal(&mut buf, area, state, false);
        (0..height)
            .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_workflow_screen_has_homes_letters_for_runs_sessions_and_duplicate() {
        let sandbox = Sandbox::new(&["alpha"]);
        write_steps(&sandbox, "alpha", "", &["scout"]);
        let mut state = sandbox.open();
        open_workflow(&mut state);

        press(&mut state, KeyCode::Char('a'));
        assert!(state.inspector.as_ref().is_some_and(|list| !list.showing_sessions()));
        press(&mut state, KeyCode::Esc);
        assert!(state.inspector.is_none());
        assert!(matches!(state.route(), Route::Bench { .. }));

        press(&mut state, KeyCode::Char('s'));
        assert!(state.inspector.as_ref().is_some_and(|list| list.showing_sessions()));
        press(&mut state, KeyCode::Esc);
        assert!(state.inspector.is_none());

        press(&mut state, KeyCode::Char('d'));
        assert_eq!(state.shortcut_labels(), vec!["\u{21B5} copy", "Esc cancel"]);
        // The question is drawn over the workflow's screen, as it is over Home.
        let text = screen(&mut state);
        assert!(text.contains("Copy as: alpha-copy"), "{text}");
        press(&mut state, KeyCode::Esc);
        assert!(matches!(state.route(), Route::Bench { .. }));

        // `d` straight after Esc closes the settings asks too.
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::Esc);
        press(&mut state, KeyCode::Char('d'));
        assert!(state.ask.is_some());
        press(&mut state, KeyCode::Esc);
        assert!(matches!(state.route(), Route::Bench { .. }));
    }

    #[test]
    fn a_workflow_is_deleted_only_after_y_from_its_screen_and_from_home() {
        let sandbox = Sandbox::new(&["alpha"]);
        let original = write_steps(&sandbox, "alpha", "", &["scout"]);
        let copy = workflow_file(&sandbox, "zz-review");
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('4'));

        // From the copy's own screen.
        press(&mut state, KeyCode::Char('d'));
        clear_line(&mut state);
        type_text(&mut state, "zz-review");
        press(&mut state, KeyCode::Enter);
        assert!(copy.exists());
        assert_eq!(state.route(), Route::Bench { workflow: "zz-review".into() });
        press(&mut state, KeyCode::Char('X'));
        assert_eq!(state.shortcut_labels(), vec!["y delete", "Esc keep"]);
        assert!(screen(&mut state).contains("Delete zz-review?"));
        // Enter is not a yes, and Esc keeps the file.
        press(&mut state, KeyCode::Enter);
        assert!(copy.exists());
        press(&mut state, KeyCode::Esc);
        assert!(copy.exists());
        assert!(matches!(state.route(), Route::Bench { .. }));
        // The menu has it too.
        press(&mut state, KeyCode::Char('g'));
        assert!(screen(&mut state).contains("Delete this workflow"));
        press(&mut state, KeyCode::Char('X'));
        assert!(state.menu.is_none());
        press(&mut state, KeyCode::Char('y'));
        assert!(!copy.exists());
        assert!(original.exists());
        assert_eq!(state.route(), Route::Library);

        // From Home, on the row of a fresh copy.
        press(&mut state, KeyCode::Char('d'));
        clear_line(&mut state);
        type_text(&mut state, "zz-review");
        press(&mut state, KeyCode::Enter);
        assert!(copy.exists());
        press(&mut state, KeyCode::Esc);
        assert_eq!(state.route(), Route::Library);
        press(&mut state, KeyCode::Home);
        for _ in 0..2 {
            if state.library.selected_entry().is_some_and(|entry| entry.name == "zz-review") {
                break;
            }
            press(&mut state, KeyCode::Down);
        }
        assert!(state.library.selected_entry().is_some_and(|entry| entry.name == "zz-review"));
        press(&mut state, KeyCode::Char('g'));
        assert!(screen(&mut state).contains("Delete"));
        press(&mut state, KeyCode::Char('X'));
        assert!(screen(&mut state).contains("Delete zz-review?"));
        press(&mut state, KeyCode::Char('n'));
        assert!(copy.exists());
        press(&mut state, KeyCode::Char('X'));
        press(&mut state, KeyCode::Char('y'));
        assert!(!copy.exists());
        assert!(original.exists());
        assert_eq!(state.route(), Route::Library);
    }

    #[test]
    fn the_launch_screen_is_a_panel_with_wrapped_text_and_its_keys_in_the_footer() {
        let sandbox = Sandbox::new(&["alpha"]);
        let head = "// @workflow-input task! text What the run should do, said in enough words that it needs a second row zzlast\n";
        write_steps(&sandbox, "alpha", head, &["scout"]);
        let mut state = sandbox.open();
        open_workflow(&mut state);
        press(&mut state, KeyCode::Char('r'));
        assert!(matches!(state.route(), Route::Configure { .. }));

        let labels = state.shortcut_labels();
        assert_eq!(labels.first().map(String::as_str), Some("\u{21B5} launch"));
        assert_eq!(labels.last().map(String::as_str), Some("PgUp/PgDn scroll"));
        assert!(labels.iter().any(|label| label == "Esc back"), "{labels:?}");

        let text = drawn_at(&mut state, 60, 30);
        assert!(text.contains("Launch alpha"), "{text}");
        // The ends of the long lines are on the screen, not past its right edge.
        assert!(text.contains("zzlast"), "{text}");
        assert!(text.contains("them."), "{text}");
        assert!(!text.contains("Follow the input editor below"), "{text}");

        // Setting an input has its own keys.
        press(&mut state, KeyCode::Char(' '));
        let labels = state.shortcut_labels();
        assert_eq!(labels.first().map(String::as_str), Some("\u{21B5} apply"));
        assert!(drawn_at(&mut state, 60, 30).contains("set task"));
    }

    #[test]
    fn the_old_preview_is_gone_from_home() {
        let sandbox = Sandbox::new(&["alpha"]);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('4'));
        press(&mut state, KeyCode::Char('p'));
        assert_eq!(state.route(), Route::Library);
        press(&mut state, KeyCode::Char('g'));
        let text = screen(&mut state);
        assert!(!text.contains("Preview"), "{text}");
        press(&mut state, KeyCode::Esc);
        // Enter on a workflow opens its one screen.
        press(&mut state, KeyCode::Enter);
        assert!(matches!(state.route(), Route::Bench { .. }));
    }

    /// A global `loop` that is one line re-exporting a workflow kept in a repository, in a
    /// folder the library does not list. Gives back the one-line file, the real one, and the line.
    fn linked_loop(sandbox: &Sandbox) -> (PathBuf, PathBuf, String) {
        let home = sandbox.root.join("home");
        let real_dir = home.join("repos/tools/src");
        let alias_dir = home.join(".pi/agent/workflows");
        std::fs::create_dir_all(&real_dir).unwrap();
        std::fs::create_dir_all(&alias_dir).unwrap();
        let real = real_dir.join("loop.workflow.ts");
        let steps =
            workflow_source::add_step(&workflow_source::empty_workflow("loop"), None, "work")
                .expect("add step");
        std::fs::write(&real, steps).unwrap();
        let alias = alias_dir.join("loop.workflow.ts");
        let line = format!("export {{ default }} from \"{}\";\n", real.display());
        std::fs::write(&alias, &line).unwrap();
        (alias, real, line)
    }

    #[test]
    fn a_one_line_re_export_opens_the_file_it_points_at() {
        let sandbox = Sandbox::new(&[]);
        let (alias, real, line) = linked_loop(&sandbox);
        let mut state = sandbox.open();
        open_workflow(&mut state);
        let text = screen(&mut state);
        for part in ["Steps · loop", "work", "Prompt · work", "Step settings · work", "Model"] {
            assert!(text.contains(part), "no {part:?} in\n{text}");
        }
        assert!(!text.contains("no defineWorkflow"), "{text}");
        assert!(!text.contains("No step is selected"), "{text}");
        assert_eq!(state.bench.as_ref().unwrap().path, real.canonicalize().unwrap());

        // An edit goes into the real file; the one line stays as it was.
        press(&mut state, KeyCode::Char('+'));
        type_text(&mut state, "check");
        press(&mut state, KeyCode::Enter);
        assert!(std::fs::read_to_string(&real).unwrap().contains("check: agent("));
        assert_eq!(std::fs::read_to_string(&alias).unwrap(), line);

        // Renaming renames the listed file, and the steps stay where they are.
        press(&mut state, KeyCode::Char('R'));
        clear_line(&mut state);
        type_text(&mut state, "zz-loop");
        press(&mut state, KeyCode::Enter);
        assert!(state.ask.is_none());
        let renamed = alias.with_file_name("zz-loop.workflow.ts");
        assert!(!alias.exists());
        assert_eq!(std::fs::read_to_string(&renamed).unwrap(), line);
        assert!(real.exists());
        assert_eq!(state.route(), Route::Bench { workflow: "zz-loop".into() });

        // X here would remove the file with the steps: it is refused.
        press(&mut state, KeyCode::Char('X'));
        assert!(state.hub.delete.is_none());
        assert!(state.notice.as_deref().is_some_and(|notice| notice.contains("link")));
        assert!(renamed.exists() && real.exists());
    }

    #[test]
    fn duplicating_a_one_line_re_export_copies_the_steps() {
        let sandbox = Sandbox::new(&[]);
        let (alias, real, line) = linked_loop(&sandbox);
        let mut state = sandbox.open();
        press(&mut state, KeyCode::Char('4'));
        press(&mut state, KeyCode::Char('d'));
        clear_line(&mut state);
        type_text(&mut state, "zz-copy");
        press(&mut state, KeyCode::Enter);
        let copy = real.with_file_name("zz-copy.workflow.ts");
        let text = std::fs::read_to_string(&copy).unwrap();
        assert!(text.contains("work: agent("), "{text}");
        assert!(text.contains("\"zz-copy\""), "{text}");
        assert_eq!(std::fs::read_to_string(&alias).unwrap(), line);
        assert_eq!(state.route(), Route::Bench { workflow: "zz-copy".into() });
    }

    #[test]
    fn a_re_export_is_followed_into_the_project_home_and_repos_and_nowhere_else() {
        let root = tempfile::tempdir().unwrap();
        let cwd = root.path().join("project");
        let home = root.path().join("home");
        let repo = home.join("repos/tools");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::create_dir_all(&repo).unwrap();
        let alias = cwd.join("alias.workflow.ts");

        // Beside it, by a relative path.
        let inside = cwd.join("task.workflow.ts");
        std::fs::write(&inside, "const inside = true;").unwrap();
        std::fs::write(&alias, r#"export { default } from "./task.workflow.ts";"#).unwrap();
        assert_eq!(reexport_target(&alias, &cwd, &home), inside.canonicalize().ok());

        // In a repository, by an absolute path in single quotes.
        let shared = repo.join("loop.workflow.ts");
        std::fs::write(&shared, "const shared = true;").unwrap();
        std::fs::write(&alias, format!("export {{ default }} from '{}';\n", shared.display()))
            .unwrap();
        assert_eq!(reexport_target(&alias, &cwd, &home), shared.canonicalize().ok());

        // Outside the project, the home folder and the repositories: not followed.
        std::fs::write(root.path().join("other.workflow.ts"), "const outside = true;").unwrap();
        std::fs::write(&alias, r#"export { default } from "../other.workflow.ts";"#).unwrap();
        assert_eq!(reexport_target(&alias, &cwd, &home), None);

        // Not a workflow file, and a package name: not followed.
        std::fs::write(cwd.join("lib.ts"), "const lib = true;").unwrap();
        std::fs::write(&alias, r#"export { default } from "./lib.ts";"#).unwrap();
        assert_eq!(reexport_target(&alias, &cwd, &home), None);
        std::fs::write(&alias, r#"export { default } from "some-package";"#).unwrap();
        assert_eq!(reexport_target(&alias, &cwd, &home), None);

        // A file with a definition of its own is itself.
        let own = format!(
            "{}\nexport {{ default }} from \"./task.workflow.ts\";\n",
            workflow_source::empty_workflow("alias")
        );
        std::fs::write(&alias, own).unwrap();
        assert_eq!(reexport_target(&alias, &cwd, &home), None);
    }

    #[test]
    fn a_run_names_the_inputs_its_code_reads_and_does_not_start_without_them() {
        let sandbox = Sandbox::new(&["alpha"]);
        let file = write_steps(&sandbox, "alpha", "", &["scout"]);
        let mut text = std::fs::read_to_string(&file).unwrap();
        text.push_str(concat!(
            "\nexport type SliceInput = { task?: string; files?: string[]; verifyCmd?: string };\n",
            "function config(input: SliceInput) {\n",
            "  const task = input.task?.trim();\n",
            "  if (!task) throw new Error(\"no task\");\n",
            "  const files = input.files ?? [];\n",
            "  if (files.length === 0) throw new Error(\"no files\");\n",
            "  return { task, files };\n",
            "}\n",
        ));
        std::fs::write(&file, text).unwrap();
        let mut state = sandbox.open();
        open_workflow(&mut state);

        assert_eq!(press(&mut state, KeyCode::Char('r')), Out::Changed);
        assert!(matches!(state.route(), Route::Configure { .. }));
        let text = screen(&mut state);
        assert!(text.contains("task (required)"), "{text}");
        assert!(text.contains("files (required)"), "{text}");
        assert!(!text.contains("declares no selectable inputs"), "{text}");
        assert!(!text.contains("Ready."), "{text}");

        // Enter starts nothing while they are missing, and Esc goes back.
        let outcome = press(&mut state, KeyCode::Enter);
        assert!(!matches!(outcome, Out::Launch { .. }), "{outcome:?}");
        assert!(matches!(state.route(), Route::Configure { .. }));
        let outcome = press(&mut state, KeyCode::Esc);
        assert!(!matches!(outcome, Out::Launch { .. }), "{outcome:?}");
        assert!(matches!(state.route(), Route::Bench { .. }));
        assert!(!state.awaiting);

        // With both set, Enter starts the run with them.
        press(&mut state, KeyCode::Char('r'));
        press(&mut state, KeyCode::Char('e'));
        clear_line(&mut state);
        state.handle_paste("{\"task\": \"x\", \"files\": [\"a.rs\"]}");
        state.handle_key(&KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        match press(&mut state, KeyCode::Enter) {
            Out::Launch { input_json, .. } => {
                let input: Value =
                    serde_json::from_str(input_json.as_deref().expect("an input")).unwrap();
                assert_eq!(input, serde_json::json!({"task": "x", "files": ["a.rs"]}));
            }
            other => panic!("expected launch, got {other:?}"),
        }
    }
}
