//! The run screen's panels, switched as on Home: a number key turns one on or off, `c` opens
//! the popup, and those left on share the space.

use crossterm::event::KeyCode;
use ratatui::layout::Rect;

use crate::views::panels::PanelSpec;

pub const RUN_PANEL_GRAPH: usize = 0;
pub const RUN_PANEL_STEPS: usize = 1;
pub const RUN_PANEL_TEXT: usize = 2;
pub const RUN_PANEL_DETAILS: usize = 3;

pub static RUN_PANELS: [PanelSpec; 4] = [
    PanelSpec { key: '1', id: "graph", label: "Graph", starts_on: true },
    PanelSpec { key: '2', id: "steps", label: "Steps", starts_on: true },
    PanelSpec { key: '3', id: "text", label: "Step text", starts_on: true },
    PanelSpec { key: '4', id: "details", label: "Details", starts_on: true },
];

/// Where the steps and the step's text are drawn, given where both would be (side by side, or
/// one above the other on a narrow screen): one alone takes the space of both.
pub fn share(
    steps: Option<Rect>,
    text: Option<Rect>,
    steps_on: bool,
    text_on: bool,
) -> (Option<Rect>, Option<Rect>) {
    let both = match (steps, text) {
        (Some(a), Some(b)) => Some(a.union(b)),
        (a, b) => a.or(b),
    };
    match (steps_on, text_on) {
        (true, true) => (steps, text),
        (true, false) => (both, None),
        (false, true) => (None, both),
        (false, false) => (None, None),
    }
}

/// `gg`: the first `g` waits for a second one.
#[derive(Debug, Default)]
pub struct TwoG {
    waiting: bool,
}

impl TwoG {
    /// True when this key completes `gg`.
    pub fn press(&mut self, code: KeyCode) -> bool {
        let is_g = code == KeyCode::Char('g');
        let second = self.waiting && is_g;
        self.waiting = is_g && !second;
        second
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::panels::{Panels, PanelsKey};
    use crossterm::event::{KeyEvent, KeyModifiers};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn the_run_screen_has_four_panels_on_the_number_keys_and_the_c_popup() {
        let mut panels = Panels::new("run", &RUN_PANELS);
        assert!((0..4).all(|index| panels.is_on(index)));
        assert_eq!(panels.handle_key(&key(KeyCode::Char('3'))), PanelsKey::Toggled(RUN_PANEL_TEXT));
        assert!(!panels.is_on(RUN_PANEL_TEXT));
        assert_eq!(panels.handle_key(&key(KeyCode::Char('5'))), PanelsKey::Unhandled);
        panels.handle_key(&key(KeyCode::Char('c')));
        assert!(panels.popup_open());
        assert_eq!(panels.handle_key(&key(KeyCode::Char('1'))), PanelsKey::Toggled(RUN_PANEL_GRAPH));
        assert!(panels.popup_open());
    }

    #[test]
    fn steps_and_text_share_the_space_and_one_alone_takes_it_all() {
        let steps = Rect::new(0, 5, 40, 20);
        let text = Rect::new(41, 5, 59, 20);
        let whole = Rect::new(0, 5, 100, 20);
        assert_eq!(share(Some(steps), Some(text), true, true), (Some(steps), Some(text)));
        assert_eq!(share(Some(steps), Some(text), true, false), (Some(whole), None));
        assert_eq!(share(Some(steps), Some(text), false, true), (None, Some(whole)));
        assert_eq!(share(Some(steps), Some(text), false, false), (None, None));
        // A narrow screen stacks them, and one alone still takes it all.
        let above = Rect::new(0, 5, 80, 9);
        let below = Rect::new(0, 15, 80, 10);
        let stacked = Rect::new(0, 5, 80, 20);
        assert_eq!(share(Some(above), Some(below), true, true), (Some(above), Some(below)));
        assert_eq!(share(Some(above), Some(below), true, false), (Some(stacked), None));
        assert_eq!(share(Some(above), Some(below), false, true), (None, Some(stacked)));
        // A screen too short for both: the one that is on takes what there is.
        assert_eq!(share(Some(steps), None, false, true), (None, Some(steps)));
    }

    #[test]
    fn gg_needs_two_gs_in_a_row() {
        let mut two = TwoG::default();
        assert!(!two.press(KeyCode::Char('g')));
        assert!(two.press(KeyCode::Char('g')));
        // The pair is used up: a third g starts again.
        assert!(!two.press(KeyCode::Char('g')));
        assert!(!two.press(KeyCode::Char('j')));
        assert!(!two.press(KeyCode::Char('g')));
        assert!(two.press(KeyCode::Char('g')));
    }
}
