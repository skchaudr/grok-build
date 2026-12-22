//! Return stack for the workflow surfaces: Library, Preview, Configure,
//! Live Run, Agent and the F4 Inspector.
//!
//! Standalone by design: nothing here knows about `AppView`, overlays, the
//! modal or the composer. The integrator maps [`Navigation::current`] to app,
//! modal and focus state, and routes Esc to [`Navigation::back`].
//!
//! Navigation only describes what is on screen. Leaving or closing a view pops
//! an entry and nothing else; it never cancels a run, so the integrator must
//! not tie execution lifetime to the stack.

/// Maximum number of locations kept on the return stack.
pub const MAX_DEPTH: usize = 16;

// Eviction keeps the root and drops the entry above it, so both must exist.
const _: () = assert!(MAX_DEPTH >= 2);

/// A workflow surface, keyed by stable workflow name (or path) and run ID.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Route {
    /// The workflow library list.
    Library,
    /// Read-only preview of a workflow definition.
    Preview { workflow: String },
    /// Settings editor for a workflow before launch.
    Configure { workflow: String },
    /// The step list of a workflow, for editing its steps and settings.
    Bench { workflow: String },
    /// Live view of a run.
    LiveRun { run_id: String },
    /// A single agent inside a run.
    Agent { run_id: String, agent_id: String },
    /// The F4 Inspector for a run.
    Inspector { run_id: String },
}

impl Route {
    /// The workflow this route is keyed by, if any.
    pub fn workflow(&self) -> Option<&str> {
        match self {
            Route::Preview { workflow }
            | Route::Configure { workflow }
            | Route::Bench { workflow } => Some(workflow),
            Route::Library
            | Route::LiveRun { .. }
            | Route::Agent { .. }
            | Route::Inspector { .. } => None,
        }
    }

    /// The run this route is keyed by, if any.
    pub fn run_id(&self) -> Option<&str> {
        match self {
            Route::LiveRun { run_id }
            | Route::Agent { run_id, .. }
            | Route::Inspector { run_id } => Some(run_id),
            Route::Library
            | Route::Preview { .. }
            | Route::Configure { .. }
            | Route::Bench { .. } => None,
        }
    }
}

/// Cursor position inside a view.
///
/// `selected_id` is the stable identity of the selected row and wins over
/// `selected` when the list has changed; `selected` is the fallback index.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    pub selected: usize,
    pub selected_id: Option<String>,
    pub viewport: usize,
}

/// A place in the workflow UI together with the cursor to restore there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub route: Route,
    pub selection: Selection,
}

impl Location {
    pub fn new(route: Route) -> Self {
        Self {
            route,
            selection: Selection::default(),
        }
    }

    pub fn with_selection(mut self, selection: Selection) -> Self {
        self.selection = selection;
        self
    }
}

/// Bounded return stack. The last entry is the location on screen.
#[derive(Debug, Clone, Default)]
pub struct Navigation {
    stack: Vec<Location>,
}

impl Navigation {
    pub fn new() -> Self {
        Self::default()
    }

    /// The location on screen, or `None` when no workflow surface is open.
    pub fn current(&self) -> Option<&Location> {
        self.stack.last()
    }

    /// Mutable access to the location on screen, for saving its cursor before
    /// navigating away.
    pub fn current_mut(&mut self) -> Option<&mut Location> {
        self.stack.last_mut()
    }

    /// Navigate to `location`.
    ///
    /// Returns `true` when a new entry was added. A route already on the stack
    /// is never duplicated: the stack unwinds to that entry instead, its saved
    /// selection is kept (the incoming one is dropped) and `false` is returned,
    /// so the caller should restore the cursor from [`Navigation::current`].
    ///
    /// At [`MAX_DEPTH`] the oldest entry above the root is dropped, so Esc
    /// still ends at the place the user started from.
    pub fn push(&mut self, location: Location) -> bool {
        if let Some(index) = self
            .stack
            .iter()
            .position(|entry| entry.route == location.route)
        {
            self.stack.truncate(index + 1);
            return false;
        }
        if self.stack.len() >= MAX_DEPTH {
            self.stack.remove(1);
        }
        self.stack.push(location);
        true
    }

    /// Esc: leave the current location and return the one to restore.
    ///
    /// `None` means the stack is exhausted and the workflow surface should
    /// close. This only changes what is shown; runs keep executing.
    pub fn back(&mut self) -> Option<&Location> {
        self.stack.pop();
        self.stack.last()
    }

    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    /// Drop every location, e.g. when the workflow surface is closed outright.
    pub fn clear(&mut self) {
        self.stack.clear();
    }
}
