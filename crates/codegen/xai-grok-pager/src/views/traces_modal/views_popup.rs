//! `V` on the board: which panels show, how rows are drawn, and the theme, with the theme previewed live as it cycles.
//! The toggles apply as they flip; Esc puts back all of them and the theme, Enter or `V` keeps them (saved to `[ui] traces_views`).

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Widget};

use super::inspect::Screen;
use crate::app::actions::Action;
use crate::app::app_view::InputOutcome;
use crate::render::line_utils::truncate_str;
use crate::theme::{Theme, ThemeKind};

/// What the board shows. Saved as a comma list: `compact,noise,no-inspector,no-strip,screen=files`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewPrefs {
    pub compact: bool,
    pub inspector: bool,
    pub strip: bool,
    pub noise: bool,
    pub screen: Screen,
}

impl Default for ViewPrefs {
    fn default() -> Self {
        Self { compact: false, inspector: true, strip: true, noise: false, screen: Screen::Timeline }
    }
}

impl ViewPrefs {
    /// Empty or unknown words leave the defaults.
    pub fn parse(s: &str) -> Self {
        let mut p = Self::default();
        for w in s.split(',').map(str::trim) {
            match w {
                "compact" => p.compact = true,
                "noise" => p.noise = true,
                "no-inspector" => p.inspector = false,
                "no-strip" => p.strip = false,
                "screen=chat" => p.screen = Screen::Chat,
                "screen=files" => p.screen = Screen::Files,
                _ => {}
            }
        }
        p
    }

    pub fn encode(&self) -> String {
        let mut w: Vec<&str> = Vec::new();
        if self.compact {
            w.push("compact");
        }
        if self.noise {
            w.push("noise");
        }
        if !self.inspector {
            w.push("no-inspector");
        }
        if !self.strip {
            w.push("no-strip");
        }
        match self.screen {
            Screen::Timeline => {}
            Screen::Chat => w.push("screen=chat"),
            Screen::Files => w.push("screen=files"),
        }
        w.join(",")
    }
}

const ROWS: [&str; 6] = ["Compact rows", "Inspector panel", "Also live strip", "Show noise sessions", "Inspector screen", "Theme"];
const THEME_ROW: usize = 5;

pub(super) struct ViewsPopup {
    cursor: usize,
    before: ViewPrefs,
    before_theme: String,
    theme: String,
}

impl ViewsPopup {
    pub(super) fn new(before: ViewPrefs) -> Self {
        let theme = Theme::current_display_id();
        Self { cursor: 0, before, before_theme: theme.clone(), theme }
    }

    fn cycle_theme(&mut self, back: bool) -> Action {
        let names: Vec<&'static str> = ThemeKind::available().iter().map(|k| k.display_name()).collect();
        let at = names.iter().position(|n| *n == self.theme);
        let n = names.len().max(1);
        let next = match at {
            Some(i) if back => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None => 0,
        };
        self.theme = names.get(next).map_or_else(|| self.theme.clone(), |s| (*s).to_string());
        Action::PreviewTheme(self.theme.clone())
    }

    /// `Some(outcome)` when the key was used; the popup stays open unless `close` is set.
    pub(super) fn key(&mut self, key: &KeyEvent, prefs: &mut ViewPrefs) -> (InputOutcome, bool) {
        let changed = || InputOutcome::Changed;
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                *prefs = self.before;
                let out = if self.theme != self.before_theme { InputOutcome::Action(Action::PreviewTheme(self.before_theme.clone())) } else { changed() };
                (out, true)
            }
            KeyCode::Enter | KeyCode::Char('V') if self.cursor != THEME_ROW || key.code == KeyCode::Char('V') => (self.commit(prefs), true),
            KeyCode::Down | KeyCode::Char('j') => {
                self.cursor = (self.cursor + 1).min(ROWS.len() - 1);
                (changed(), false)
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.cursor = self.cursor.saturating_sub(1);
                (changed(), false)
            }
            KeyCode::Char('t') | KeyCode::Right | KeyCode::Char('l') if self.cursor == THEME_ROW || key.code == KeyCode::Char('t') => {
                (InputOutcome::Action(self.cycle_theme(false)), false)
            }
            KeyCode::Left | KeyCode::Char('h') if self.cursor == THEME_ROW => (InputOutcome::Action(self.cycle_theme(true)), false),
            KeyCode::Enter => (self.commit(prefs), true),
            KeyCode::Char(' ') | KeyCode::Right | KeyCode::Left | KeyCode::Char('l') | KeyCode::Char('h') => {
                match self.cursor {
                    0 => prefs.compact = !prefs.compact,
                    1 => prefs.inspector = !prefs.inspector,
                    2 => prefs.strip = !prefs.strip,
                    3 => prefs.noise = !prefs.noise,
                    4 => prefs.screen = prefs.screen.next(),
                    _ => return (InputOutcome::Action(self.cycle_theme(false)), false),
                }
                (changed(), false)
            }
            _ => (InputOutcome::Unchanged, false),
        }
    }

    fn commit(&self, prefs: &ViewPrefs) -> InputOutcome {
        let views = (*prefs != self.before).then(|| Action::SetTracesViews(prefs.encode()));
        let theme = (self.theme != self.before_theme).then(|| Action::SetTheme(self.theme.clone()));
        match (theme, views) {
            (Some(t), Some(v)) => InputOutcome::ActionPair(t, v),
            (Some(a), None) | (None, Some(a)) => InputOutcome::Action(a),
            (None, None) => InputOutcome::Changed,
        }
    }

    pub(super) fn render(&self, buf: &mut Buffer, area: Rect, prefs: &ViewPrefs, theme: &Theme) {
        let theme = &theme.solid();
        let w = 46u16.min(area.width.saturating_sub(2));
        let h = (ROWS.len() as u16 + 4).min(area.height.saturating_sub(1));
        if w < 30 || h < 6 {
            return;
        }
        let r = Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h);
        let bg = theme.bg_base;
        ratatui::widgets::Clear.render(r, buf);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme.selection_border).bg(bg))
            .title(Span::styled(" Views & themes ", Style::default().fg(theme.text_primary).bg(bg).add_modifier(Modifier::BOLD)))
            .title_bottom(Span::styled(" Space toggle · t theme · Enter keep · Esc undo ", theme.dim().bg(bg)))
            .style(Style::default().bg(bg));
        let inner = block.inner(r);
        block.render(r, buf);
        for (i, label) in ROWS.iter().enumerate() {
            let y = inner.y + 1 + i as u16;
            if y >= inner.y + inner.height {
                break;
            }
            let value = match i {
                0 => check(prefs.compact),
                1 => check(prefs.inspector),
                2 => check(prefs.strip),
                3 => check(prefs.noise),
                4 => format!("‹ {} ›", prefs.screen.name()),
                _ => format!("‹ {} ›", self.theme),
            };
            let on = i == self.cursor;
            let rowbg = if on { theme.bg_highlight } else { bg };
            let style = Style::default().fg(if on { theme.accent_user } else { theme.text_primary }).bg(rowbg);
            let text_w = inner.width as usize;
            let pad = text_w.saturating_sub(label.chars().count() + value.chars().count() + 3);
            let line = Line::from(vec![
                Span::styled(format!(" {label}"), style),
                Span::styled(" ".repeat(pad), style),
                Span::styled(truncate_str(&value, text_w.saturating_sub(label.chars().count() + 3)), style.add_modifier(Modifier::BOLD)),
                Span::styled(" ", style),
            ]);
            buf.set_line(inner.x, y, &line, inner.width);
        }
    }
}

fn check(on: bool) -> String {
    if on { "[x]".into() } else { "[ ]".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_round_trip_and_default_when_empty() {
        assert_eq!(ViewPrefs::parse(""), ViewPrefs::default());
        let p = ViewPrefs { compact: true, inspector: false, strip: false, noise: true, screen: Screen::Files };
        assert_eq!(ViewPrefs::parse(&p.encode()), p);
        assert_eq!(ViewPrefs::default().encode(), "");
    }

    #[test]
    fn esc_puts_the_toggles_back() {
        let mut prefs = ViewPrefs::default();
        let mut pop = ViewsPopup::new(prefs);
        let key = |c| KeyEvent::new(c, crossterm::event::KeyModifiers::NONE);
        pop.key(&key(KeyCode::Char(' ')), &mut prefs);
        assert!(prefs.compact);
        let (_, close) = pop.key(&key(KeyCode::Esc), &mut prefs);
        assert!(close);
        assert_eq!(prefs, ViewPrefs::default());
    }

    #[test]
    fn enter_keeps_the_toggles_and_saves_them() {
        let mut prefs = ViewPrefs::default();
        let mut pop = ViewsPopup::new(prefs);
        let key = |c| KeyEvent::new(c, crossterm::event::KeyModifiers::NONE);
        pop.key(&key(KeyCode::Down), &mut prefs);
        pop.key(&key(KeyCode::Char(' ')), &mut prefs);
        assert!(!prefs.inspector);
        let (out, close) = pop.key(&key(KeyCode::Enter), &mut prefs);
        assert!(close);
        assert!(matches!(out, InputOutcome::Action(Action::SetTracesViews(s)) if s == "no-inspector"));
    }

    #[test]
    fn cycling_the_theme_previews_it() {
        let mut prefs = ViewPrefs::default();
        let mut pop = ViewsPopup::new(prefs);
        let key = |c| KeyEvent::new(c, crossterm::event::KeyModifiers::NONE);
        let (out, close) = pop.key(&key(KeyCode::Char('t')), &mut prefs);
        assert!(!close);
        assert!(matches!(out, InputOutcome::Action(Action::PreviewTheme(_))));
    }
}
