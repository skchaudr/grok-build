//! Library of launchable user workflows, discovered the way PIW does.
//!
//! Discovery only reads directory entries: workflow files are never opened,
//! parsed or executed here. The integrator routes actions and owns all other
//! I/O.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// File suffixes that mark a workflow file, in match order.
const WORKFLOW_FILE_SUFFIXES: [&str; 4] = [
    ".workflow.ts",
    ".workflow.js",
    ".workflow.mts",
    ".workflow.mjs",
];

/// Source label for workflows found under `<cwd>/.pi/workflows`.
pub const SOURCE_PROJECT: &str = "project";
/// Source label for workflows found under `<home>/.pi/agent/workflows`.
pub const SOURCE_GLOBAL: &str = "global";

/// A launchable workflow file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub source: String,
}

/// Directories scanned for user workflow files, in precedence order.
pub fn search_dirs(cwd: &Path, home: &Path) -> [(PathBuf, &'static str); 2] {
    [
        (cwd.join(".pi").join("workflows"), SOURCE_PROJECT),
        (
            home.join(".pi").join("agent").join("workflows"),
            SOURCE_GLOBAL,
        ),
    ]
}

/// Workflow name for a file name, or `None` if it is not a workflow file.
pub fn workflow_file_stem(file_name: &str) -> Option<&str> {
    WORKFLOW_FILE_SUFFIXES
        .iter()
        .find_map(|suffix| file_name.strip_suffix(suffix))
}

/// Discover user workflows: project entries first, then unshadowed global
/// ones. Within a directory, entries are ordered by file name, and the first
/// file for a given name wins.
pub fn discover(cwd: &Path, home: &Path) -> Vec<Entry> {
    let mut discovered = Vec::new();
    let mut seen_names = HashSet::new();
    for (dir, source) in search_dirs(cwd, home) {
        for file_name in list_workflow_files(&dir) {
            let Some(name) = workflow_file_stem(&file_name) else {
                continue;
            };
            // A bare suffix (e.g. `.workflow.ts`) has no name to launch by.
            if name.is_empty() || !seen_names.insert(name.to_string()) {
                continue;
            }
            discovered.push(Entry {
                name: name.to_string(),
                path: dir.join(&file_name),
                source: source.to_string(),
            });
        }
    }
    discovered
}

/// Sorted workflow file names in `dir`. A missing or unreadable directory
/// yields nothing.
fn list_workflow_files(dir: &Path) -> Vec<String> {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read_dir
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| workflow_file_stem(name).is_some())
        .collect();
    names.sort();
    names
}

/// Whether `entry` matches `query`. Matching is case-insensitive; every
/// whitespace-separated term must appear in the name or the source.
pub fn matches(entry: &Entry, query: &str) -> bool {
    let name = entry.name.to_lowercase();
    let source = entry.source.to_lowercase();
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .all(|term| name.contains(&term) || source.contains(&term))
}

/// Indices into `entries` that match `query`, in discovery order. An empty
/// query matches everything.
pub fn filter(entries: &[Entry], query: &str) -> Vec<usize> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| matches(entry, query))
        .map(|(index, _)| index)
        .collect()
}

/// Why the library has nothing to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyState {
    /// No workflow files exist in the project or global directories.
    NoWorkflows,
    /// Workflows exist, but none match the current query.
    NoMatches,
}

impl EmptyState {
    pub fn message(self) -> &'static str {
        match self {
            EmptyState::NoWorkflows => {
                "No workflows found. Add *.workflow.ts files to .pi/workflows or ~/.pi/agent/workflows."
            }
            EmptyState::NoMatches => "No workflows match the search.",
        }
    }
}

/// Searchable, navigable list of discovered workflows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkflowLibrary {
    entries: Vec<Entry>,
    query: String,
    /// Indices into `entries` that match `query`.
    visible: Vec<usize>,
    /// Position within `visible`.
    selected: usize,
}

impl WorkflowLibrary {
    pub fn new(entries: Vec<Entry>) -> Self {
        let visible = (0..entries.len()).collect();
        Self {
            entries,
            query: String::new(),
            visible,
            selected: 0,
        }
    }

    /// Replace the entries (e.g. after rediscovery), keeping the query and,
    /// where it is still visible, the selected workflow.
    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        let previous = self.selected_entry().map(|entry| entry.name.clone());
        self.entries = entries;
        self.refilter(previous.as_deref());
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Set the search query, keeping the selected workflow where it is still
    /// visible and otherwise selecting the first match.
    pub fn set_query(&mut self, query: impl Into<String>) {
        let previous = self.selected_entry().map(|entry| entry.name.clone());
        self.query = query.into();
        self.refilter(previous.as_deref());
    }

    pub fn push_query_char(&mut self, ch: char) {
        let mut query = self.query.clone();
        query.push(ch);
        self.set_query(query);
    }

    pub fn pop_query_char(&mut self) {
        let mut query = self.query.clone();
        if query.pop().is_some() {
            self.set_query(query);
        }
    }

    pub fn clear_query(&mut self) {
        self.set_query(String::new());
    }

    /// Entries matching the query, in discovery order.
    pub fn visible(&self) -> impl Iterator<Item = &Entry> + '_ {
        self.visible.iter().map(|&index| &self.entries[index])
    }

    pub fn visible_len(&self) -> usize {
        self.visible.len()
    }

    /// Position of the selection within the visible entries, if any.
    pub fn selected_index(&self) -> Option<usize> {
        (self.selected < self.visible.len()).then_some(self.selected)
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        self.visible
            .get(self.selected)
            .map(|&index| &self.entries[index])
    }

    /// Select a position within the visible entries, clamped to the last one.
    pub fn select(&mut self, position: usize) {
        self.selected = position.min(self.visible.len().saturating_sub(1));
    }

    /// Move the selection down one entry, wrapping to the top.
    pub fn select_next(&mut self) {
        if !self.visible.is_empty() {
            self.selected = (self.selected + 1) % self.visible.len();
        }
    }

    /// Move the selection up one entry, wrapping to the bottom.
    pub fn select_previous(&mut self) {
        if !self.visible.is_empty() {
            self.selected = (self.selected + self.visible.len() - 1) % self.visible.len();
        }
    }

    pub fn select_first(&mut self) {
        self.selected = 0;
    }

    pub fn select_last(&mut self) {
        self.selected = self.visible.len().saturating_sub(1);
    }

    /// Move the selection by a page of `rows` entries without wrapping.
    pub fn select_page(&mut self, rows: usize, down: bool) {
        let target = if down {
            self.selected.saturating_add(rows)
        } else {
            self.selected.saturating_sub(rows)
        };
        self.select(target);
    }

    /// First visible position to render so the selection stays within a
    /// window of `rows` entries, given the previous scroll `offset`.
    pub fn scroll_offset(&self, offset: usize, rows: usize) -> usize {
        if rows == 0 || self.visible.is_empty() {
            return 0;
        }
        let max_offset = self.visible.len().saturating_sub(rows);
        let offset = if self.selected < offset {
            self.selected
        } else if self.selected >= offset + rows {
            self.selected + 1 - rows
        } else {
            offset
        };
        offset.min(max_offset)
    }

    /// Why nothing is visible, or `None` when there are entries to show.
    pub fn empty_state(&self) -> Option<EmptyState> {
        if self.entries.is_empty() {
            Some(EmptyState::NoWorkflows)
        } else if self.visible.is_empty() {
            Some(EmptyState::NoMatches)
        } else {
            None
        }
    }

    fn refilter(&mut self, keep_selected: Option<&str>) {
        self.visible = filter(&self.entries, &self.query);
        self.selected = keep_selected
            .and_then(|name| {
                self.visible
                    .iter()
                    .position(|&index| self.entries[index].name == name)
            })
            .unwrap_or(0);
    }
}
