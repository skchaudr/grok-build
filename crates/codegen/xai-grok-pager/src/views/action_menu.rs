//! One popup that holds every action of a workflow screen, with settings shown beside their
//! current value. `g` opens it; choosing a row hands the screen the key that row stands for,
//! so the menu never has behavior of its own. It holds actions and settings only: moving through
//! a list is not in it. `g` again closes it.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;
use xai_grok_pager_render::theme::Theme;

const MENU_W: u16 = 44;
const HINT_W: u16 = 6;
const VALUE_W: u16 = 10;
const MARKER: &str = "\u{25B8}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    label: &'static str,
    /// The keys the screen receives, in order. Empty for a non-selectable section heading.
    keys: Vec<KeyCode>,
    /// The current value of a setting; choosing it keeps the menu open.
    value: Option<String>,
    /// True when this row is a non-selectable section heading.
    section: bool,
}

impl MenuItem {
    pub fn section(label: &'static str) -> Self {
        Self { label, keys: Vec::new(), value: None, section: true }
    }

    pub fn action(label: &'static str, key: KeyCode) -> Self {
        Self::sequence(label, vec![key])
    }

    pub fn sequence(label: &'static str, keys: Vec<KeyCode>) -> Self {
        Self { label, keys, value: None, section: false }
    }

    pub fn toggle(label: &'static str, key: KeyCode, on: bool) -> Self {
        Self::setting(label, key, if on { "on" } else { "off" })
    }

    pub fn setting(label: &'static str, key: KeyCode, value: &str) -> Self {
        Self { label, keys: vec![key], value: Some(value.to_string()), section: false }
    }

    fn is_selectable(&self) -> bool {
        !self.section
    }

    fn hint(&self) -> String {
        match self.keys.as_slice() {
            [KeyCode::Enter] => "\u{21B5}".to_string(),
            [KeyCode::Tab] => "Tab".to_string(),
            [KeyCode::Char(' ')] => "Space".to_string(),
            [KeyCode::Char(c)] => c.to_string(),
            [KeyCode::F(n)] => format!("F{n}"),
            _ => String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuOutcome {
    Unchanged,
    Changed,
    Close,
    /// Send these keys to the screen. `stay` keeps the menu open, for a setting.
    Choose { keys: Vec<KeyEvent>, stay: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionMenu {
    title: String,
    items: Vec<MenuItem>,
    selected: usize,
}

impl ActionMenu {
    pub fn new(title: impl Into<String>, items: Vec<MenuItem>) -> Self {
        let selected = items.iter().position(MenuItem::is_selectable).unwrap_or(0);
        Self { title: title.into(), items, selected }
    }

    /// Fresh values after a setting changed; the selection stays on the same row.
    pub fn set_items(&mut self, items: Vec<MenuItem>) {
        self.selected = self.selected.min(items.len().saturating_sub(1));
        if items.get(self.selected).is_some_and(|i| !i.is_selectable()) {
            self.selected = items.iter().position(MenuItem::is_selectable).unwrap_or(0);
        }
        self.items = items;
    }

    fn step_selectable(&self, forward: bool) -> usize {
        let len = self.items.len();
        if len == 0 {
            return 0;
        }
        for step in 1..=len {
            let idx = if forward {
                (self.selected + step) % len
            } else {
                (self.selected + len - step) % len
            };
            if self.items[idx].is_selectable() {
                return idx;
            }
        }
        self.selected
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> MenuOutcome {
        if key.kind == KeyEventKind::Release
            || key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return MenuOutcome::Unchanged;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'g') => MenuOutcome::Close,
            KeyCode::Down | KeyCode::Char('j') => self.select(self.step_selectable(true)),
            KeyCode::Up | KeyCode::Char('k') => self.select(self.step_selectable(false)),
            KeyCode::Enter | KeyCode::Char(' ') => self.choose(self.selected),
            code => {
                match self
                    .items
                    .iter()
                    .position(|item| item.is_selectable() && item.keys == [code])
                {
                    Some(index) => {
                        self.selected = index;
                        self.choose(index)
                    }
                    None => MenuOutcome::Unchanged,
                }
            }
        }
    }

    fn select(&mut self, index: usize) -> MenuOutcome {
        if index == self.selected {
            return MenuOutcome::Unchanged;
        }
        self.selected = index;
        MenuOutcome::Changed
    }

    fn choose(&self, index: usize) -> MenuOutcome {
        match self.items.get(index) {
            Some(item) if item.is_selectable() => MenuOutcome::Choose {
                keys: item.keys.iter().map(|code| KeyEvent::new(*code, KeyModifiers::NONE)).collect(),
                stay: item.value.is_some(),
            },
            _ => MenuOutcome::Close,
        }
    }

    pub fn render(&self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let theme = &theme.solid();
        let w = area.width.saturating_sub(2).min(MENU_W);
        let h = area.height.min(self.items.len() as u16 + 5);
        if w < 24 || h < 6 {
            return;
        }
        let x = area.x + (area.width - w) / 2;
        let y = area.y + (area.height - h) / 2;
        let clear = Style::reset().bg(theme.bg_base).fg(theme.text_primary);
        let border = Style::default().fg(theme.selection_border);
        let inner = usize::from(w - 2);
        for row in y..y + h {
            buf.set_string(x, row, " ".repeat(usize::from(w)), clear);
            buf.set_string(x, row, "\u{2502}", border);
            buf.set_string(x + w - 1, row, "\u{2502}", border);
        }
        let line = "\u{2500}".repeat(inner);
        buf.set_string(x, y, format!("\u{256D}{line}\u{256E}"), border);
        buf.set_string(x, y + h - 1, format!("\u{2570}{line}\u{256F}"), border);
        let title = format!(" {} ", self.title);
        let title_w = title.width().min(inner);
        let title_x = x + 1 + ((inner - title_w) / 2) as u16;
        buf.set_stringn(title_x, y, title, inner, border.add_modifier(Modifier::BOLD));

        let rows = usize::from(h - 5);
        let first = (self.selected + 1).saturating_sub(rows);
        let hint_x = x + w - 1 - HINT_W;
        let value_x = hint_x - VALUE_W;
        for (offset, (index, item)) in self.items.iter().enumerate().skip(first).take(rows).enumerate() {
            let row = y + 2 + offset as u16;
            if item.section {
                let heading = format!("── {} ", item.label);
                let pad = inner.saturating_sub(heading.width() + 3);
                let full = format!("{heading}{}", "─".repeat(pad));
                buf.set_stringn(
                    x + 2,
                    row,
                    full,
                    inner.saturating_sub(2),
                    Style::default().fg(theme.gray).add_modifier(Modifier::BOLD),
                );
                continue;
            }
            let selected = index == self.selected;
            let label = if selected {
                buf.set_string(x + 2, row, MARKER, Style::default().fg(theme.accent_assistant));
                Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text_secondary)
            };
            let label_end = if item.value.is_some() { value_x } else { hint_x };
            let label_w = usize::from(label_end - (x + 4)) - 1;
            buf.set_stringn(x + 4, row, item.label, label_w, label);
            if let Some(value) = &item.value {
                let color = if value == "off" { theme.gray } else { theme.accent_assistant };
                buf.set_stringn(value_x, row, value, usize::from(VALUE_W) - 1, Style::default().fg(color));
            }
            buf.set_stringn(hint_x, row, item.hint(), usize::from(HINT_W), Style::default().fg(theme.gray));
        }
        let footer = "\u{21B5} choose   Esc close";
        buf.set_stringn(x + 4, y + h - 2, footer, inner - 3, Style::default().fg(theme.gray));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn menu() -> ActionMenu {
        ActionMenu::new(
            "land-hub",
            vec![
                MenuItem::action("Open", KeyCode::Enter),
                MenuItem::toggle("Graph", KeyCode::Char('v'), false),
                MenuItem::action("Refresh", KeyCode::Char('r')),
            ],
        )
    }

    #[test]
    fn g_closes_the_menu_and_is_not_a_way_to_scroll() {
        let mut menu = menu();
        assert_eq!(menu.handle_key(&key(KeyCode::Char('g'))), MenuOutcome::Close);
        assert_eq!(menu.handle_key(&key(KeyCode::Home)), MenuOutcome::Unchanged);
    }

    #[test]
    fn a_row_key_chooses_its_row_and_a_setting_keeps_the_menu_open() {
        let mut menu = menu();
        assert_eq!(
            menu.handle_key(&key(KeyCode::Char('v'))),
            MenuOutcome::Choose { keys: vec![key(KeyCode::Char('v'))], stay: true }
        );
        assert_eq!(
            menu.handle_key(&key(KeyCode::Char('r'))),
            MenuOutcome::Choose { keys: vec![key(KeyCode::Char('r'))], stay: false }
        );
    }

    #[test]
    fn enter_chooses_the_highlighted_row() {
        let mut menu = menu();
        assert_eq!(menu.handle_key(&key(KeyCode::Down)), MenuOutcome::Changed);
        assert_eq!(
            menu.handle_key(&key(KeyCode::Enter)),
            MenuOutcome::Choose { keys: vec![key(KeyCode::Char('v'))], stay: true }
        );
    }

}
