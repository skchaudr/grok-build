//! Panels that share one screen, in the manner of abtop: a number key turns a panel on or off,
//! those left on share the space, and `c` opens a popup that lists every panel with on or off,
//! and the theme. The popup stays open while things change. What is on is remembered per screen
//! in `<grok home>/hub-panels`, one `screen=word,word` line each.

use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

use crate::theme::{Theme, ThemeKind};

/// The least height a panel is drawn at: its border and one row.
pub const MIN_PANEL_H: u16 = 3;
/// Panels sit in two columns from this width.
const TWO_COLUMNS_FROM: u16 = 100;
/// Below `TWO_COLUMNS_FROM` and from this width, panels sit in two columns when one column
/// would leave each of them fewer than `COMFORT_H` rows.
const NARROW_COLUMNS_FROM: u16 = 60;
/// The height a panel needs to be more than a sliver: its border and four rows.
const COMFORT_H: u16 = 6;

/// How many columns `on` panels sit in when `area` is laid out.
fn column_count(area: Rect, on: usize) -> usize {
    if on < 2 || area.width < NARROW_COLUMNS_FROM {
        return 1;
    }
    if area.width >= TWO_COLUMNS_FROM {
        return 2;
    }
    let one_column = u16::try_from(on).unwrap_or(u16::MAX).saturating_mul(COMFORT_H);
    if one_column > area.height { 2 } else { 1 }
}
/// The least width of a popup; it grows to hold its longest name and its longest value.
const POPUP_W: u16 = 44;
/// Marks a theme that is shown for the session and never written to the config file.
const SESSION_THEME: &str = "session:";
const MARKER: &str = "\u{25BA}";

/// One panel of a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelSpec {
    /// The key that turns it on and off.
    pub key: char,
    /// The word it is saved under.
    pub id: &'static str,
    pub label: &'static str,
    pub starts_on: bool,
}

/// What a key did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelsKey {
    /// Not a panel key; the screen handles it.
    Unhandled,
    Changed,
    /// This panel was turned on or off, and the choice was saved.
    Toggled(usize),
    /// Show this theme for the session. The value is marked by `for_session`, so the pager
    /// applies it without writing the config file.
    Theme(String),
}

/// Where each panel that fits is drawn, and how many that are on did not fit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub shown: Vec<(usize, Rect)>,
    pub hidden: usize,
}

struct Popup {
    cursor: usize,
    theme: String,
}

pub struct Panels {
    screen: &'static str,
    specs: &'static [PanelSpec],
    on: Vec<bool>,
    popup: Option<Popup>,
    store: Option<PathBuf>,
    error: Option<String>,
    /// The first row of the screen's key list while `?` shows it.
    help: Option<usize>,
}

/// The file every screen's panel choices are kept in.
pub fn store_path() -> Option<PathBuf> {
    let home = xai_grok_shell::util::grok_home::grok_home();
    (home.as_os_str() != ".").then(|| home.join("hub-panels"))
}

impl Panels {
    /// The panels of `screen`, as they start. Nothing is read or saved until `remember_in`.
    pub fn new(screen: &'static str, specs: &'static [PanelSpec]) -> Self {
        Self {
            screen,
            specs,
            on: specs.iter().map(|spec| spec.starts_on).collect(),
            popup: None,
            store: None,
            error: None,
            help: None,
        }
    }

    /// Read this screen's saved choice from `store`, and save every later change there.
    pub fn remember_in(&mut self, store: Option<PathBuf>) {
        if let Some(saved) = store.as_deref().and_then(|path| read_screen(path, self.screen)) {
            self.apply(&saved);
        }
        self.store = store;
    }

    pub fn specs(&self) -> &'static [PanelSpec] {
        self.specs
    }

    pub fn is_on(&self, index: usize) -> bool {
        self.on.get(index).copied().unwrap_or(false)
    }

    /// Turn a panel on or off and save the choice.
    pub fn set(&mut self, index: usize, on: bool) {
        if let Some(slot) = self.on.get_mut(index)
            && *slot != on
        {
            *slot = on;
            self.save();
        }
    }

    pub fn popup_open(&self) -> bool {
        self.popup.is_some()
    }

    pub fn open_popup(&mut self) {
        self.popup = Some(Popup { cursor: 0, theme: Theme::current_display_id() });
    }

    pub fn close_popup(&mut self) {
        self.popup = None;
    }

    /// Whether `?` is showing the screen's keys.
    pub fn help_open(&self) -> bool {
        self.help.is_some()
    }

    pub fn open_help(&mut self) {
        self.help = Some(0);
    }

    /// A key while the keys show: the arrows scroll them and any other key closes them.
    pub fn help_key(&mut self, key: &KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        let Some(scroll) = self.help.as_mut() else {
            return;
        };
        match help_scroll(key) {
            Some(delta) => *scroll = scroll.saturating_add_signed(delta),
            None => self.help = None,
        }
    }

    /// The screen's keys, centred in `area`. Draws nothing while they are closed.
    pub fn render_help(
        &mut self,
        buf: &mut Buffer,
        area: Rect,
        title: &str,
        keys: &[(&str, &str)],
        theme: &Theme,
    ) {
        if let Some(scroll) = self.help.as_mut() {
            render_help(buf, area, title, keys, scroll, theme);
        }
    }

    /// Why the last save did not happen, once.
    pub fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }

    /// `live,steps,no-library`: every panel, so a saved line never depends on the defaults.
    pub fn encode(&self) -> String {
        self.specs
            .iter()
            .zip(&self.on)
            .map(|(spec, on)| if *on { spec.id.to_string() } else { format!("no-{}", spec.id) })
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Unknown words are skipped; a panel that is not named keeps its value.
    pub fn apply(&mut self, saved: &str) {
        for word in saved.split(',').map(str::trim) {
            let (id, on) = match word.strip_prefix("no-") {
                Some(id) => (id, false),
                None => (word, true),
            };
            if let Some(index) = self.specs.iter().position(|spec| spec.id == id) {
                self.on[index] = on;
            }
        }
    }

    /// A number key switches its panel and `c` opens the popup. While the popup is open it takes
    /// the arrows, Enter, Space and Esc too, and stays open until Esc.
    pub fn handle_key(&mut self, key: &KeyEvent) -> PanelsKey {
        if key.kind == KeyEventKind::Release
            || key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return PanelsKey::Unhandled;
        }
        let rows = self.specs.len() + 1;
        let Some(popup) = self.popup.as_mut() else {
            return match key.code {
                KeyCode::Char('c') => {
                    self.open_popup();
                    PanelsKey::Changed
                }
                KeyCode::Char(c) => self.toggle_key(c),
                _ => PanelsKey::Unhandled,
            };
        };
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'c') => {
                self.popup = None;
                PanelsKey::Changed
            }
            KeyCode::Down | KeyCode::Char('j') => {
                popup.cursor = (popup.cursor + 1) % rows;
                PanelsKey::Changed
            }
            KeyCode::Up | KeyCode::Char('k') => {
                popup.cursor = (popup.cursor + rows - 1) % rows;
                PanelsKey::Changed
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ' | 'l') => {
                let cursor = popup.cursor;
                self.change(cursor, false)
            }
            KeyCode::Left | KeyCode::Char('h') => {
                let cursor = popup.cursor;
                self.change(cursor, true)
            }
            KeyCode::Char(c) => self.toggle_key(c),
            _ => PanelsKey::Unhandled,
        }
    }

    fn toggle_key(&mut self, key: char) -> PanelsKey {
        match self.specs.iter().position(|spec| spec.key == key) {
            Some(index) => self.toggle(index),
            None => PanelsKey::Unhandled,
        }
    }

    fn toggle(&mut self, index: usize) -> PanelsKey {
        let on = !self.is_on(index);
        self.set(index, on);
        PanelsKey::Toggled(index)
    }

    /// Row 0 of the popup is the theme; the rest are the panels in order.
    fn change(&mut self, cursor: usize, back: bool) -> PanelsKey {
        if cursor == 0 {
            self.cycle_theme(back)
        } else {
            self.toggle(cursor - 1)
        }
    }

    fn cycle_theme(&mut self, back: bool) -> PanelsKey {
        let Some(popup) = self.popup.as_mut() else {
            return PanelsKey::Unhandled;
        };
        let Some(next) = next_theme(&popup.theme, back) else {
            return PanelsKey::Unhandled;
        };
        popup.theme = next;
        PanelsKey::Theme(for_session(&popup.theme))
    }

    fn save(&mut self) {
        let Some(path) = self.store.as_deref() else {
            return;
        };
        if let Err(error) = write_screen(path, self.screen, &self.encode()) {
            self.error = Some(format!("panels not saved: {error}"));
        }
    }

    /// Split `area` evenly among the panels that are on.
    pub fn layout(&self, area: Rect) -> Layout {
        self.layout_weighted(area, &[])
    }

    /// Split `area` among the panels that are on: one column, or two when it is wide or when one
    /// column would leave each panel a sliver (`column_count`). `wants` is
    /// how many rows each panel has to show, by index; a panel that is not named takes any share.
    /// Each gets at least `MIN_PANEL_H`, a panel with little to show leaves its rows to the
    /// others, and no row is left under the panels. Those that do not fit are counted, and one
    /// row is left for naming them.
    pub fn layout_weighted(&self, area: Rect, wants: &[(usize, u16)]) -> Layout {
        let on: Vec<usize> = (0..self.specs.len()).filter(|&index| self.on[index]).collect();
        let columns = column_count(area, on.len());
        let fit = |height: u16| usize::from(height / MIN_PANEL_H) * columns;
        let mut height = area.height;
        if on.len() > fit(height) {
            height = height.saturating_sub(1);
        }
        let shown = on.len().min(fit(height));
        let hidden = on.len() - shown;
        let need = |index: usize| {
            wants
                .iter()
                .find(|(of, _)| *of == index)
                .map_or(u16::MAX, |(_, want)| want.saturating_add(2).max(MIN_PANEL_H))
        };
        let mut out = Vec::with_capacity(shown);
        if shown > 0 {
            let left = shown.div_ceil(columns);
            let left_w = if shown > left { area.width / 2 } else { area.width };
            for (column, ids) in [&on[..left], &on[left..shown]].into_iter().enumerate() {
                if ids.is_empty() {
                    continue;
                }
                let (x, w) = if column == 0 {
                    (area.x, left_w)
                } else {
                    (area.x + left_w, area.width - left_w)
                };
                let needs: Vec<u16> = ids.iter().map(|&index| need(index)).collect();
                let mut y = area.y;
                for (&index, h) in ids.iter().zip(Self::share_rows(height, &needs)) {
                    out.push((index, Rect::new(x, y, w, h)));
                    y += h;
                }
            }
        }
        Layout { shown: out, hidden }
    }

    /// Heights for one column of panels. Every panel starts at `MIN_PANEL_H`; the rest is handed
    /// out a row at a time to those still short of what they need, and what is left when all
    /// have enough goes to the one that needs most (the last of them on a tie).
    fn share_rows(height: u16, needs: &[u16]) -> Vec<u16> {
        let mut rows = vec![MIN_PANEL_H; needs.len()];
        let mut left = height.saturating_sub(MIN_PANEL_H.saturating_mul(needs.len() as u16));
        while left > 0 {
            let mut gave = false;
            for (row, need) in rows.iter_mut().zip(needs) {
                if left == 0 {
                    break;
                }
                if *row < *need {
                    *row += 1;
                    left -= 1;
                    gave = true;
                }
            }
            if !gave {
                break;
            }
        }
        if left > 0
            && let Some((most, _)) = needs.iter().enumerate().max_by_key(|(_, need)| **need)
        {
            rows[most] += left;
        }
        rows
    }

    /// The names of the panels that are on and have no place in `layout`.
    pub fn hidden_labels(&self, layout: &Layout) -> Vec<&'static str> {
        self.specs
            .iter()
            .enumerate()
            .filter(|(index, _)| {
                self.is_on(*index) && !layout.shown.iter().any(|(shown, _)| shown == index)
            })
            .map(|(_, spec)| spec.label)
            .collect()
    }

    /// The width of the rows inside a panel when `area` is laid out.
    pub fn inner_width(&self, area: Rect) -> u16 {
        let on = self.on.iter().filter(|on| **on).count();
        let columns = column_count(area, on) as u16;
        (area.width / columns).saturating_sub(4)
    }

    /// The popup, centred in `area`. Draws nothing while it is closed.
    pub fn render_popup(&self, buf: &mut Buffer, area: Rect, theme: &Theme) {
        let Some(popup) = self.popup.as_ref() else {
            return;
        };
        let mut items = vec![("Theme".to_string(), popup.theme.clone())];
        for (index, spec) in self.specs.iter().enumerate() {
            let value = if self.is_on(index) { "on" } else { "off" };
            items.push((format!("{} ({})", spec.label, spec.key), value.to_string()));
        }
        // Wide enough for any theme, so the popup keeps its size while the row changes.
        let widest = theme_names().iter().map(|name| name.width()).max().unwrap_or(0);
        Self::draw_rows(buf, area, "Panels", &items, popup.cursor, widest, theme);
    }

    /// A popup of names and their values, centred in `area`, with the row at `cursor` marked.
    fn draw_rows(
        buf: &mut Buffer,
        area: Rect,
        title: &str,
        items: &[(String, String)],
        cursor: usize,
        widest_value: usize,
        theme: &Theme,
    ) {
        let theme = &theme.solid();
        let rows = items.len();
        let name_w = items.iter().map(|(name, _)| name.width()).max().unwrap_or(0);
        let value_w = items
            .iter()
            .map(|(_, value)| value.width())
            .max()
            .unwrap_or(0)
            .max(widest_value);
        // Border, marker, name, a gap, value, a space and the border.
        let wanted = u16::try_from(name_w + value_w + 8).unwrap_or(u16::MAX).max(POPUP_W);
        let w = area.width.saturating_sub(2).min(wanted);
        let h = area.height.min(rows as u16 + 4);
        if w < 30 || h < 5 {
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
        let title = format!(" {title} ");
        let title_x = x + 1 + ((inner - title.width().min(inner)) / 2) as u16;
        buf.set_stringn(title_x, y, title, inner, border.add_modifier(Modifier::BOLD));

        let visible = usize::from(h - 4);
        let first = (cursor + 1).saturating_sub(visible);
        // In a narrow window the value keeps its width before the name does.
        let value_w = u16::try_from(value_w).unwrap_or(u16::MAX).min(w - 16);
        let value_x = x + w - 2 - value_w;
        let label_w = usize::from(value_x - (x + 4)).saturating_sub(1);
        for (offset, index) in (first..rows).take(visible).enumerate() {
            let row = y + 1 + offset as u16;
            let (label, value) = items[index].clone();
            let selected = index == cursor;
            let label_style = if selected {
                buf.set_string(x + 2, row, MARKER, Style::default().fg(theme.accent_assistant));
                Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text_secondary)
            };
            buf.set_stringn(x + 4, row, label, label_w, label_style);
            let color = match value.as_str() {
                "off" => theme.gray,
                "on" => theme.accent_assistant,
                _ => theme.text_primary,
            };
            buf.set_stringn(
                value_x,
                row,
                value,
                usize::from(value_w),
                Style::default().fg(color),
            );
        }
        let footer = "Enter/Space to change   Esc close";
        buf.set_stringn(x + 4, y + h - 2, footer, inner - 3, Style::default().fg(theme.gray));
    }
}

/// Every theme the theme row offers: `auto`, then the shipped ones.
fn theme_names() -> Vec<&'static str> {
    std::iter::once(ThemeKind::Auto)
        .chain(ThemeKind::available().iter().copied())
        .map(ThemeKind::display_name)
        .collect()
}

/// `name` marked as a theme for this session only. A name that is marked already is kept.
pub fn for_session(name: &str) -> String {
    if name.starts_with(SESSION_THEME) {
        name.to_string()
    } else {
        format!("{SESSION_THEME}{name}")
    }
}

/// The theme name inside a value marked by `for_session`; None for any other value.
pub fn session_theme(value: &str) -> Option<&str> {
    value.strip_prefix(SESSION_THEME)
}

/// The theme after `current`, or the one before it: `auto` and the shipped ones, round and
/// round. A theme that is not among them (a Pi theme) goes to `auto`.
pub fn next_theme(current: &str, back: bool) -> Option<String> {
    let names = theme_names();
    let n = names.len();
    let next = match names.iter().position(|name| *name == current) {
        Some(i) if back => (i + n - 1) % n,
        Some(i) => (i + 1) % n,
        None => 0,
    };
    Some(names[next].to_string())
}

/// What a key did in a `Choices` popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoicesKey {
    Unhandled,
    Moved,
    /// Change the value of this row: to the next one, or back to the one before.
    Change { row: usize, back: bool },
    Close,
}

/// A popup of named values with the look and the keys of the panels popup, for a screen whose
/// settings are not panels. The screen names the rows and changes the values; the popup stays
/// open until Esc.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    cursor: usize,
}

impl Choices {
    pub fn handle_key(&mut self, key: &KeyEvent, rows: usize) -> ChoicesKey {
        if key.kind == KeyEventKind::Release
            || key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            || rows == 0
        {
            return ChoicesKey::Unhandled;
        }
        self.cursor = self.cursor.min(rows - 1);
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'c') => ChoicesKey::Close,
            KeyCode::Down | KeyCode::Char('j') => {
                self.cursor = (self.cursor + 1) % rows;
                ChoicesKey::Moved
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.cursor = (self.cursor + rows - 1) % rows;
                ChoicesKey::Moved
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char(' ' | 'l') => {
                ChoicesKey::Change { row: self.cursor, back: false }
            }
            KeyCode::Left | KeyCode::Char('h') => {
                ChoicesKey::Change { row: self.cursor, back: true }
            }
            _ => ChoicesKey::Unhandled,
        }
    }

    /// The popup, centred in `area`: one row per `(name, value)`.
    pub fn render(
        &self,
        buf: &mut Buffer,
        area: Rect,
        title: &str,
        items: &[(String, String)],
        theme: &Theme,
    ) {
        let cursor = self.cursor.min(items.len().saturating_sub(1));
        Panels::draw_rows(buf, area, title, items, cursor, 0, theme);
    }
}

/// How far a key scrolls a screen's key list; None for a key that closes it.
pub fn help_scroll(key: &KeyEvent) -> Option<isize> {
    match key.code {
        KeyCode::Down | KeyCode::Char('j') => Some(1),
        KeyCode::Up | KeyCode::Char('k') => Some(-1),
        KeyCode::PageDown => Some(10),
        KeyCode::PageUp => Some(-10),
        _ => None,
    }
}

/// The keys of one screen, in a popup centred in `area`. `scroll` is the first row shown; it is
/// pulled back so the last rows never leave a gap, and the border says which rows show when not
/// all of them fit.
pub fn render_help(
    buf: &mut Buffer,
    area: Rect,
    title: &str,
    keys: &[(&str, &str)],
    scroll: &mut usize,
    theme: &Theme,
) {
    let theme = &theme.solid();
    let key_w = keys.iter().map(|(key, _)| key.width()).max().unwrap_or(0);
    let what_w = keys.iter().map(|(_, what)| what.width()).max().unwrap_or(0);
    let title = format!(" Keys \u{00B7} {title} ");
    let wanted = (key_w + what_w + 9).max(title.width() + 4);
    let w = area.width.min(u16::try_from(wanted).unwrap_or(u16::MAX));
    let h = area.height.min(u16::try_from(keys.len() + 4).unwrap_or(u16::MAX));
    if w < 24 || h < 5 {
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
    let title_x = x + 1 + ((inner - title.width().min(inner)) / 2) as u16;
    buf.set_stringn(title_x, y, title, inner, border.add_modifier(Modifier::BOLD));

    let visible = usize::from(h - 4);
    *scroll = (*scroll).min(keys.len().saturating_sub(visible));
    let key_style = Style::default().fg(theme.command).add_modifier(Modifier::BOLD);
    let what_style = Style::default().fg(theme.text_primary);
    let what_x = x.saturating_add(3).saturating_add(key_w as u16).saturating_add(3);
    let what_room = usize::from((x + w - 1).saturating_sub(what_x)).saturating_sub(1);
    for (offset, (key, what)) in keys.iter().skip(*scroll).take(visible).enumerate() {
        let row = y + 2 + offset as u16;
        buf.set_stringn(x + 3, row, key, inner.saturating_sub(3), key_style);
        if what_room > 0 {
            buf.set_stringn(what_x, row, what, what_room, what_style);
        }
    }
    if keys.len() > visible {
        let more = format!(" {}-{} of {} ", *scroll + 1, *scroll + visible, keys.len());
        let more_w = more.width();
        if more_w + 2 <= inner {
            let at = x + w - 2 - more_w as u16;
            buf.set_stringn(at, y + h - 1, more, more_w, Style::default().fg(theme.gray));
        }
    }
}

/// Draw one panel's border and title; the rectangle inside it is returned for its rows.
/// An area too small for a border returns an empty rectangle.
pub fn frame(
    buf: &mut Buffer,
    rect: Rect,
    key: char,
    title: &str,
    focused: bool,
    theme: &Theme,
) -> Rect {
    if rect.width < 6 || rect.height < 3 {
        return Rect::new(rect.x, rect.y, 0, 0);
    }
    let border = Style::default().fg(if focused { theme.selection_border } else { theme.gray });
    let inner_w = usize::from(rect.width - 2);
    let line = "\u{2500}".repeat(inner_w);
    buf.set_string(rect.x, rect.y, format!("\u{256D}{line}\u{256E}"), border);
    buf.set_string(rect.x, rect.y + rect.height - 1, format!("\u{2570}{line}\u{256F}"), border);
    for row in rect.y + 1..rect.y + rect.height - 1 {
        buf.set_string(rect.x, row, "\u{2502}", border);
        buf.set_string(rect.x + rect.width - 1, row, "\u{2502}", border);
    }
    let head = format!(" {key} ");
    let head_w = head.width();
    let room = inner_w.saturating_sub(2);
    // The focused panel's key is drawn as a filled tag, whatever the theme's border colours are.
    let head_style = if focused {
        Style::default().fg(theme.canvas()).bg(theme.accent_assistant).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.accent_assistant)
    };
    buf.set_stringn(rect.x + 2, rect.y, &head, room, head_style);
    let title_style = if focused {
        Style::default().fg(theme.text_primary).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_secondary)
    };
    buf.set_stringn(
        rect.x + 2 + head_w as u16,
        rect.y,
        format!("{title} "),
        room.saturating_sub(head_w),
        title_style,
    );
    Rect::new(rect.x + 2, rect.y + 1, rect.width - 4, rect.height - 2)
}

/// Say which rows of a scrolled panel show, on the border under `inner` (the rectangle `frame`
/// returned): ` 5-17 of 17 `. Draws nothing when every row fits.
pub fn more(buf: &mut Buffer, inner: Rect, first: usize, total: usize, theme: &Theme) {
    let visible = usize::from(inner.height);
    let y = inner.y + inner.height;
    if visible == 0 || total <= visible || y >= buf.area.y + buf.area.height {
        return;
    }
    let last = first.saturating_add(visible).min(total);
    let text = format!(" {}-{} of {} ", first.saturating_add(1).min(total), last, total);
    let w = text.width();
    if w > usize::from(inner.width) {
        return;
    }
    let x = inner.x + inner.width - w as u16;
    buf.set_stringn(x, y, text, w, Style::default().fg(theme.gray));
}

fn read_screen(path: &Path, screen: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let prefix = format!("{screen}=");
    text.lines().find_map(|line| line.strip_prefix(&prefix)).map(str::to_string)
}

/// Replace this screen's line and keep every other screen's.
fn write_screen(path: &Path, screen: &str, value: &str) -> std::io::Result<()> {
    let old = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let prefix = format!("{screen}=");
    let mut lines: Vec<String> = old
        .lines()
        .filter(|line| !line.starts_with(&prefix))
        .map(str::to_string)
        .collect();
    lines.push(format!("{prefix}{value}"));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, lines.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    static SPECS: [PanelSpec; 3] = [
        PanelSpec { key: '1', id: "live", label: "Live", starts_on: true },
        PanelSpec { key: '2', id: "steps", label: "Steps", starts_on: true },
        PanelSpec { key: '3', id: "library", label: "Library", starts_on: false },
    ];

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn panels() -> Panels {
        Panels::new("home", &SPECS)
    }

    #[test]
    fn starts_as_the_specs_say_and_the_saved_words_round_trip() {
        let mut first = panels();
        assert_eq!(first.encode(), "live,steps,no-library");
        first.handle_key(&key(KeyCode::Char('3')));
        first.handle_key(&key(KeyCode::Char('1')));
        assert_eq!(first.encode(), "no-live,steps,library");
        let mut second = panels();
        second.apply(&first.encode());
        assert!(!second.is_on(0) && second.is_on(1) && second.is_on(2));
    }

    #[test]
    fn unknown_and_missing_words_leave_the_start_values() {
        let mut panels = panels();
        panels.apply("nonsense,,no-steps");
        assert!(panels.is_on(0));
        assert!(!panels.is_on(1));
        assert!(!panels.is_on(2));
    }

    #[test]
    fn a_number_key_turns_its_panel_on_and_off() {
        let mut panels = panels();
        assert_eq!(panels.handle_key(&key(KeyCode::Char('3'))), PanelsKey::Toggled(2));
        assert!(panels.is_on(2));
        assert_eq!(panels.handle_key(&key(KeyCode::Char('3'))), PanelsKey::Toggled(2));
        assert!(!panels.is_on(2));
        assert_eq!(panels.handle_key(&key(KeyCode::Char('9'))), PanelsKey::Unhandled);
    }

    #[test]
    fn the_popup_stays_open_while_panels_change_and_esc_closes_it() {
        let mut panels = panels();
        panels.handle_key(&key(KeyCode::Char('c')));
        assert!(panels.popup_open());
        panels.handle_key(&key(KeyCode::Down));
        assert_eq!(panels.handle_key(&key(KeyCode::Enter)), PanelsKey::Toggled(0));
        assert!(!panels.is_on(0));
        assert!(panels.popup_open());
        assert_eq!(panels.handle_key(&key(KeyCode::Char('3'))), PanelsKey::Toggled(2));
        assert!(panels.popup_open());
        panels.handle_key(&key(KeyCode::Esc));
        assert!(!panels.popup_open());
    }

    #[test]
    fn the_theme_row_hands_back_a_theme_for_the_session_and_stays_open() {
        let mut panels = panels();
        panels.handle_key(&key(KeyCode::Char('c')));
        match panels.handle_key(&key(KeyCode::Char(' '))) {
            PanelsKey::Theme(value) => {
                let name = session_theme(&value).expect("a theme for the session only");
                assert!(theme_names().iter().any(|offered| *offered == name), "{name}");
            }
            other => panic!("expected a theme, got {other:?}"),
        }
        assert!(panels.popup_open());
    }

    #[test]
    fn a_session_theme_is_marked_once_and_read_back() {
        let marked = for_session("grokday");
        assert_eq!(session_theme(&marked), Some("grokday"));
        assert_eq!(for_session(&marked), marked);
        assert_eq!(session_theme("grokday"), None);
        assert_eq!(session_theme("pi:dark"), None);
    }

    #[test]
    fn long_theme_names_show_whole_at_80_columns() {
        let area = Rect::new(0, 0, 80, 24);
        let mut rows = Vec::new();
        for name in ["monosami-ink", "monosami-ink-light", "jetbrains-islands-light"] {
            let mut panels = panels();
            panels.open_popup();
            panels.popup.as_mut().unwrap().theme = name.to_string();
            let mut buf = Buffer::empty(area);
            panels.render_popup(&mut buf, area, &Theme::current());
            let text = drawn(&buf, area);
            let row = text
                .lines()
                .find(|line| line.contains("Theme"))
                .unwrap_or_else(|| panic!("no theme row:\n{text}"))
                .to_string();
            assert!(row.contains(name), "{row}");
            assert!(text.contains("Esc close"), "{text}");
            rows.push(row);
        }
        assert!(!rows[0].contains("monosami-ink-light"), "{}", rows[0]);
        assert_ne!(rows[0], rows[1]);
    }

    #[test]
    fn each_screen_remembers_its_own_panels() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("hub-panels");
        let mut home = panels();
        home.remember_in(Some(store.clone()));
        home.handle_key(&key(KeyCode::Char('3')));
        let mut run = Panels::new("run", &SPECS);
        run.remember_in(Some(store.clone()));
        run.handle_key(&key(KeyCode::Char('1')));

        let mut home_again = panels();
        home_again.remember_in(Some(store.clone()));
        assert!(home_again.is_on(0) && home_again.is_on(2));
        let mut run_again = Panels::new("run", &SPECS);
        run_again.remember_in(Some(store));
        assert!(!run_again.is_on(0) && !run_again.is_on(2));
    }

    #[test]
    fn panels_left_on_share_the_space() {
        let mut panels = panels();
        let area = Rect::new(0, 0, 80, 30);
        let two = panels.layout(area);
        assert_eq!(two.hidden, 0);
        assert_eq!(two.shown, vec![(0, Rect::new(0, 0, 80, 15)), (1, Rect::new(0, 15, 80, 15))]);
        panels.handle_key(&key(KeyCode::Char('2')));
        assert_eq!(panels.layout(area).shown, vec![(0, area)]);
    }

    #[test]
    fn a_wide_screen_gets_two_columns() {
        let mut panels = panels();
        panels.handle_key(&key(KeyCode::Char('3')));
        let layout = panels.layout(Rect::new(0, 0, 120, 20));
        assert_eq!(
            layout.shown,
            vec![
                (0, Rect::new(0, 0, 60, 10)),
                (1, Rect::new(0, 10, 60, 10)),
                (2, Rect::new(60, 0, 60, 20)),
            ]
        );
    }

    fn drawn(buf: &Buffer, area: Rect) -> String {
        (area.y..area.y + area.height)
            .map(|y| (area.x..area.x + area.width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_choices_popup_moves_and_hands_back_the_row_to_change() {
        let mut choices = Choices::default();
        assert_eq!(choices.handle_key(&key(KeyCode::Down), 3), ChoicesKey::Moved);
        assert_eq!(
            choices.handle_key(&key(KeyCode::Char(' ')), 3),
            ChoicesKey::Change { row: 1, back: false }
        );
        assert_eq!(
            choices.handle_key(&key(KeyCode::Left), 3),
            ChoicesKey::Change { row: 1, back: true }
        );
        choices.handle_key(&key(KeyCode::Up), 3);
        choices.handle_key(&key(KeyCode::Up), 3);
        assert_eq!(
            choices.handle_key(&key(KeyCode::Enter), 3),
            ChoicesKey::Change { row: 2, back: false }
        );
        assert_eq!(choices.handle_key(&key(KeyCode::Char('z')), 3), ChoicesKey::Unhandled);
        assert_eq!(choices.handle_key(&key(KeyCode::Esc), 3), ChoicesKey::Close);
    }

    #[test]
    fn a_choices_popup_draws_each_name_beside_its_value() {
        let choices = Choices::default();
        let items = vec![
            ("Only active".to_string(), "off".to_string()),
            ("Order".to_string(), "recent".to_string()),
        ];
        let area = Rect::new(0, 0, 60, 12);
        let mut buf = Buffer::empty(area);
        choices.render(&mut buf, area, "Filters", &items, &Theme::current());
        let text = drawn(&buf, area);
        assert!(text.contains(" Filters "), "{text}");
        assert!(text.contains("Only active") && text.contains("recent"), "{text}");
        assert!(text.contains("Esc close"), "{text}");
    }

    #[test]
    fn the_theme_row_goes_round_through_auto_both_ways() {
        let names = theme_names();
        assert_eq!(names[0], "auto");
        assert!(names.len() > 1, "{names:?}");
        let last = names[names.len() - 1];
        assert_eq!(next_theme(last, false).as_deref(), Some("auto"));
        assert_eq!(next_theme("auto", true).as_deref(), Some(last));
        assert_eq!(next_theme("auto", false).as_deref(), Some(names[1]));
        assert_eq!(next_theme(names[1], true).as_deref(), Some("auto"));

        // Forward from auto, every theme comes up once before auto does again.
        let mut at = "auto".to_string();
        let mut seen = Vec::new();
        for _ in 0..names.len() {
            seen.push(at.clone());
            at = next_theme(&at, false).expect("a theme");
        }
        assert_eq!(at, "auto");
        assert_eq!(seen, names);

        // A theme that is not in the list, such as a Pi theme, goes to auto either way.
        assert_eq!(next_theme("pi:dark", false).as_deref(), Some("auto"));
        assert_eq!(next_theme("pi:dark", true).as_deref(), Some("auto"));
    }


    #[test]
    fn panels_that_do_not_fit_are_counted_not_dropped_silently() {
        let panels = panels();
        // Too narrow for a second column.
        let layout = panels.layout(Rect::new(0, 0, 50, 5));
        assert_eq!(layout.shown.len(), 1);
        assert_eq!(layout.hidden, 1);
        // One row is left free for naming them.
        assert_eq!(layout.shown[0].1.height, 4);
        assert_eq!(panels.hidden_labels(&layout), vec!["Steps"]);
        // One more row and both fit.
        let layout = panels.layout(Rect::new(0, 0, 50, 6));
        assert_eq!(layout.hidden, 0);
        assert!(panels.hidden_labels(&layout).is_empty());
    }

    static SIX: [PanelSpec; 6] = [
        PanelSpec { key: '1', id: "a", label: "A", starts_on: true },
        PanelSpec { key: '2', id: "b", label: "B", starts_on: true },
        PanelSpec { key: '3', id: "c", label: "C", starts_on: true },
        PanelSpec { key: '4', id: "d", label: "D", starts_on: true },
        PanelSpec { key: '5', id: "e", label: "E", starts_on: true },
        PanelSpec { key: '6', id: "f", label: "F", starts_on: true },
    ];

    #[test]
    fn at_80_columns_six_panels_sit_in_two_columns_not_six_slivers() {
        let mut panels = Panels::new("home", &SIX);
        let area = Rect::new(0, 0, 80, 22);
        let layout = panels.layout(area);
        assert_eq!(layout.hidden, 0);
        assert_eq!(layout.shown.len(), 6);
        for (index, rect) in &layout.shown {
            assert_eq!(rect.width, 40, "panel {index}");
            assert!(rect.height >= 7, "panel {index}: {rect:?}");
        }
        assert_eq!(panels.inner_width(area), 36);
        // Each column is filled to the bottom.
        let left: u16 = layout.shown[..3].iter().map(|(_, rect)| rect.height).sum();
        let right: u16 = layout.shown[3..].iter().map(|(_, rect)| rect.height).sum();
        assert_eq!((left, right), (22, 22));

        // Three panels have room in one column and keep the full width.
        for key in ['4', '5', '6'] {
            panels.handle_key(&key_of(key));
        }
        let layout = panels.layout(area);
        assert!(layout.shown.iter().all(|(_, rect)| rect.width == 80), "{layout:?}");
        assert_eq!(panels.inner_width(area), 76);
    }

    fn key_of(c: char) -> KeyEvent {
        key(KeyCode::Char(c))
    }

    #[test]
    fn a_scrolled_panel_says_which_rows_show_on_its_border() {
        let theme = Theme::current();
        let area = Rect::new(0, 0, 40, 6);
        let mut buf = Buffer::empty(area);
        let inner = frame(&mut buf, area, '5', "Models", true, &theme);
        more(&mut buf, inner, 2, 10, &theme);
        let text = drawn(&buf, area);
        let last = text.lines().last().unwrap();
        assert!(last.contains(" 3-6 of 10 "), "{text}");
        assert!(last.starts_with('\u{2570}') && last.ends_with('\u{256F}'), "{text}");

        // Every row fits: the border stays plain.
        let mut buf = Buffer::empty(area);
        let inner = frame(&mut buf, area, '5', "Models", true, &theme);
        more(&mut buf, inner, 0, 4, &theme);
        assert!(!drawn(&buf, area).contains(" of "));
    }

    #[test]
    fn a_panel_with_little_to_show_leaves_its_rows_to_the_others() {
        let panels = panels();
        let area = Rect::new(0, 0, 80, 22);
        // One row and seventeen rows: the first takes its border and one row.
        let layout = panels.layout_weighted(area, &[(0, 1), (1, 17)]);
        assert_eq!(
            layout.shown,
            vec![(0, Rect::new(0, 0, 80, 3)), (1, Rect::new(0, 3, 80, 19))]
        );
        // Neither needs it all: no row is left blank under them.
        let layout = panels.layout_weighted(area, &[(0, 1), (1, 5)]);
        assert_eq!(
            layout.shown,
            vec![(0, Rect::new(0, 0, 80, 3)), (1, Rect::new(0, 3, 80, 19))]
        );
        // Both have more than fits: they share.
        let layout = panels.layout_weighted(area, &[(0, 17), (1, 30)]);
        assert_eq!(
            layout.shown,
            vec![(0, Rect::new(0, 0, 80, 11)), (1, Rect::new(0, 11, 80, 11))]
        );
    }
}
