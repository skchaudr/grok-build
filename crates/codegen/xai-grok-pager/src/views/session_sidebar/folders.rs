//! Which sessions of each project the list shows: the newest few, and always the ones that matter now.
//! The rest sit behind one line per project, so many projects fit on a screen.

use std::collections::HashSet;

use super::{Cursor, Item, Line, SessionSidebar};
use crate::app::agent::AgentId;
use crate::views::dashboard::DashboardRowId;

/// Rows a project shows before the others go behind its last line.
const NEWEST: usize = 2;

/// Rows that stay in view: those opened up by the user, and those already on screen when the list took the keyboard.
#[derive(Debug, Default)]
pub(super) struct Folders {
    unfolded: HashSet<String>,
    held: Vec<(DashboardRowId, Option<String>)>,
}

impl Folders {
    fn holds(&self, item: &Item) -> bool {
        self.held
            .iter()
            .any(|(id, session)| item.is_same(id, session.as_deref()))
    }
}

impl SessionSidebar {
    /// The visual lines under `+ New Agent`: spacer, each project's header with count, 2-line session cards, and the line for the rest.
    /// In flat modes (`Recent` / `Active`), emits 2-line cards directly without project headers or folding.
    pub(super) fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::with_capacity(self.items.len().min(200) * 3);
        let push_card = |lines: &mut Vec<Line>, idx: usize, alone: bool| {
            lines.push(Line::RowTop(idx));
            if !alone {
                lines.push(Line::RowSub(idx));
            }
        };
        if !self.mode.is_grouped() {
            for idx in 0..self.items.len() {
                push_card(&mut lines, idx, self.alone);
            }
            return lines;
        }
        let mut start = 0;
        let mut first_group = true;
        for run in self.items.chunk_by(|a, b| a.project == b.project) {
            let Some(first) = run.first() else { continue };
            if !first_group {
                lines.push(Line::Spacer);
            }
            first_group = false;
            lines.push(Line::Header {
                at: start,
                count: run.len(),
            });
            let unfolded = self.folders.unfolded.contains(&first.project);
            let shown: Vec<usize> = run
                .iter()
                .enumerate()
                .filter(|(at, item)| unfolded || *at < NEWEST || self.stays_in_view(item))
                .map(|(at, _)| start + at)
                .collect();
            let hidden = run.len() - shown.len();
            // One session takes no more room than the line that would stand for it.
            if hidden <= 1 {
                for idx in start..start + run.len() {
                    push_card(&mut lines, idx, self.alone);
                }
            } else {
                for idx in shown {
                    push_card(&mut lines, idx, self.alone);
                }
                lines.push(Line::More { at: start, hidden });
            }
            if unfolded && run.len() > NEWEST + 1 {
                lines.push(Line::More {
                    at: start,
                    hidden: 0,
                });
            }
            start += run.len();
        }
        lines
    }

    fn stays_in_view(&self, item: &Item) -> bool {
        item.is_live()
            || item.background
            || self
                .shown
                .is_some_and(|open| item.id == DashboardRowId::TopLevel(open))
            || matches!(&self.cursor, Cursor::Row { id, session } if item.is_same(id, session.as_deref()))
            || self.folders.holds(item)
    }

    /// While the list has the keyboard, a row that was on screen does not fold away under the cursor.
    pub(super) fn hold_shown_rows(&mut self, lines: &[Line]) {
        if !self.focused {
            self.folders.held.clear();
            return;
        }
        for line in lines {
            if let Line::RowTop(i) = line
                && let Some(item) = self.items.get(*i)
                && !self.folders.holds(item)
            {
                self.folders
                    .held
                    .push((item.id.clone(), item.session.clone()));
            }
        }
    }

    pub(super) fn is_cursor_line(&self, line: &Line) -> bool {
        let item = |i: &usize| self.items.get(*i);
        match (&self.cursor, line) {
            (Cursor::Row { id, session }, Line::RowTop(i) | Line::RowSub(i)) => {
                item(i).is_some_and(|item| item.is_same(id, session.as_deref()))
            }
            (Cursor::More { project }, Line::More { at, .. }) => {
                item(at).is_some_and(|item| item.project == *project)
            }
            _ => false,
        }
    }

    pub(super) fn is_open_line(&self, line: &Line, open: Option<AgentId>) -> bool {
        matches!((line, open), (Line::RowTop(i) | Line::RowSub(i), Some(open))
            if self.items.get(*i).is_some_and(|item| item.id == DashboardRowId::TopLevel(open)))
    }

    /// The project under the cursor, and whether the cursor is on the line for its other sessions.
    fn cursor_project(&self) -> Option<(String, bool)> {
        match &self.cursor {
            Cursor::New => None,
            Cursor::More { project } => Some((project.clone(), true)),
            Cursor::Row { .. } => self.selected().map(|item| (item.project.clone(), false)),
        }
    }

    /// Hint for Enter on the line that stands for a project's other sessions; `None` on any other line.
    pub(crate) fn more_hint(&self) -> Option<&'static str> {
        let Cursor::More { project } = &self.cursor else {
            return None;
        };
        Some(if self.folders.unfolded.contains(project) {
            "show fewer"
        } else {
            "show all"
        })
    }

    /// On the line for a project's other sessions: show them, or fold them away again. False on any other line.
    pub(crate) fn toggle_more(&mut self) -> bool {
        let Cursor::More { project } = &self.cursor else {
            return false;
        };
        let unfold = !self.folders.unfolded.contains(project);
        self.unfold(unfold)
    }

    /// Toggle showing all sessions vs only the newest for the project under the cursor.
    pub(crate) fn toggle_project_fold(&mut self) -> bool {
        if !self.mode.is_grouped() {
            return false;
        }
        let Some((project, _)) = self.cursor_project() else {
            return false;
        };
        let unfold = !self.folders.unfolded.contains(&project);
        self.unfold(unfold)
    }

    /// Show every session of the project under the cursor, or only its newest. True when that changed the list.
    pub(crate) fn unfold(&mut self, unfold: bool) -> bool {
        if !self.mode.is_grouped() {
            return false;
        }
        let Some((project, on_more)) = self.cursor_project() else {
            return false;
        };
        let index = self.cursor_index();
        if unfold {
            if !self.folders.unfolded.insert(project) {
                return false;
            }
            if on_more {
                // The first session that was behind the line takes its place.
                self.set_cursor_index(index);
            }
        } else {
            if !self.folders.unfolded.remove(&project) {
                return false;
            }
            let of_project: Vec<_> = self
                .items
                .iter()
                .filter(|item| item.project == project)
                .map(|item| (item.id.clone(), item.session.clone()))
                .collect();
            self.folders.held.retain(|held| !of_project.contains(held));
            self.cursor = Cursor::More { project };
            if self.cursor_index() == 0 {
                // Enough of its rows stay in view that nothing is left to stand for.
                self.set_cursor_index(index.min(self.stops()));
            }
        }
        // A click while the chat has the keyboard must not jump to the open chat's row.
        self.follow = self.focused;
        self.scrolled = !self.focused;
        true
    }
}
