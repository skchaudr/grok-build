//! Glass: page, scrollback, tool-panel and code-block backgrounds become `Color::Reset`, so the terminal's
//! own translucent/blurred backdrop shows through while each theme keeps tinted chrome (`bg_light`,
//! selections, hover, pills, and softly accent-tinted borders/dividers) so themes stay visually distinct.
//!
//! [`Theme::current`] is the only place that applies it, clearing `bg_base`, `bg_terminal`, `scrollbar_bg`,
//! `bg_dark` and `md_code_bg` while keeping `bg_light` and tinting chrome borders toward the theme's accents.
//! Three rules keep the rest of the program readable:
//!
//! - Code that measures contrast, blends, or uses the page colour as ink asks for [`Theme::canvas`], which still
//!   answers with the theme's own background.
//! - Popups open a [`solid_scope`], inside which `Theme::current` hands out the opaque palette, and pass on
//!   [`Theme::solid`] where they were given a theme.
//! - Palettes with no background of their own (`terminal`, minimal mode, the transparent Pi themes) are left alone.

use std::cell::Cell;
use std::marker::PhantomData;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::style::Color;

use super::tokyonight::Theme;

/// Off until the config is read; see `appearance::cache::prime`.
static ENABLED: AtomicBool = AtomicBool::new(false);

/// The page, panel, and border colours glass modified on the current palette.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Page {
    base: Color,
    terminal: Color,
    scrollbar: Color,
    dark: Color,
    md_code: Color,
    prompt_border: Color,
    prompt_border_active: Color,
    selection_border: Color,
    hover_border: Color,
    scrollbar_fg: Color,
}

static PAGE: RwLock<Option<Page>> = RwLock::new(None);

thread_local! {
    /// Set while a popup draws on this thread.
    static SOLID: Cell<bool> = const { Cell::new(false) };
}

/// Whether the glass switch is on.
#[must_use]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Turn glass on or off for this process. Writing `[ui] glass` is the settings dispatcher's job.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Restores the previous scope when dropped.
#[must_use = "the scope ends when this is dropped"]
pub struct Scope {
    previous: bool,
    /// The flag lives on this thread, so the guard must stay on it.
    _not_send: PhantomData<*const ()>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        SOLID.with(|s| s.set(self.previous));
    }
}

fn scope(solid: bool) -> Scope {
    Scope {
        previous: SOLID.with(|s| s.replace(solid)),
        _not_send: PhantomData,
    }
}

/// For a popup: until the guard drops, `Theme::current` keeps its opaque backgrounds on this thread.
pub fn solid_scope() -> Scope {
    scope(true)
}

/// For a part of the page drawn while a [`solid_scope`] is open.
pub fn page_scope() -> Scope {
    scope(false)
}

/// Last step of `Theme::current`.
pub(super) fn apply(theme: Theme) -> Theme {
    if !enabled() {
        return theme;
    }
    if theme.bg_base == Color::Reset {
        remember(None);
        return theme;
    }
    remember(Some(Page {
        base: theme.bg_base,
        terminal: theme.bg_terminal,
        scrollbar: theme.scrollbar_bg,
        dark: theme.bg_dark,
        md_code: theme.md_code_bg,
        prompt_border: theme.prompt_border,
        prompt_border_active: theme.prompt_border_active,
        selection_border: theme.selection_border,
        hover_border: theme.hover_border,
        scrollbar_fg: theme.scrollbar_fg,
    }));
    if SOLID.with(Cell::get) {
        return theme;
    }
    let tint = |base: Color, accent: Color, weight: f32| {
        crate::render::color::blend_color(base, accent, weight).unwrap_or(base)
    };
    Theme {
        bg_base: Color::Reset,
        bg_terminal: Color::Reset,
        scrollbar_bg: Color::Reset,
        bg_dark: Color::Reset,
        md_code_bg: Color::Reset,
        prompt_border: tint(theme.prompt_border, theme.accent_assistant, 0.30),
        prompt_border_active: tint(theme.prompt_border_active, theme.accent_user, 0.45),
        selection_border: tint(theme.selection_border, theme.accent_user, 0.40),
        hover_border: tint(theme.hover_border, theme.accent_model, 0.28),
        scrollbar_fg: tint(theme.scrollbar_fg, theme.accent_model, 0.35),
        ..theme
    }
}

/// The palette in use has no page colour of its own, so a stored one would belong to another theme.
pub(super) fn forget() {
    if enabled() {
        remember(None);
    }
}

fn remember(page: Option<Page>) {
    // Every frame asks for the palette many times; it changes only with the theme.
    if stored() != page {
        *PAGE.write().unwrap_or_else(|e| e.into_inner()) = page;
    }
}

fn stored() -> Option<Page> {
    *PAGE.read().unwrap_or_else(|e| e.into_inner())
}

/// What a page background stands for: itself, or under glass the theme colour that `Reset` replaced.
#[must_use]
pub fn canvas_of(color: Color) -> Color {
    if color != Color::Reset || !enabled() {
        return color;
    }
    stored().map_or(color, |page| page.base)
}

impl Theme {
    /// The theme's own page colour, for contrast, blending and ink. Paint backgrounds with `bg_base` instead.
    #[must_use]
    pub fn canvas(&self) -> Color {
        canvas_of(self.bg_base)
    }

    /// This palette with its opaque page and panel backgrounds back, for a popup that was handed the page's theme.
    #[must_use]
    pub fn solid(self) -> Self {
        if self.bg_base != Color::Reset || !enabled() {
            return self;
        }
        match stored() {
            Some(page) => Self {
                bg_base: page.base,
                bg_terminal: page.terminal,
                scrollbar_bg: page.scrollbar,
                bg_dark: page.dark,
                md_code_bg: page.md_code,
                prompt_border: page.prompt_border,
                prompt_border_active: page.prompt_border_active,
                selection_border: page.selection_border,
                hover_border: page.hover_border,
                scrollbar_fg: page.scrollbar_fg,
                ..self
            },
            None => self,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use ratatui::style::Color;

    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    struct StateGuard {
        enabled: bool,
        page: Option<Page>,
    }

    impl Drop for StateGuard {
        fn drop(&mut self) {
            set_enabled(self.enabled);
            remember(self.page);
        }
    }

    #[test]
    fn glass_clears_panel_backgrounds_and_solid_restores_them() {
        let _lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _guard = StateGuard {
            enabled: enabled(),
            page: stored(),
        };

        let bg_base = Color::Rgb(10, 11, 12);
        let bg_terminal = Color::Rgb(20, 21, 22);
        let scrollbar_bg = Color::Rgb(30, 31, 32);
        let bg_light = Color::Rgb(40, 41, 42);
        let bg_dark = Color::Rgb(50, 51, 52);
        let md_code_bg = Color::Rgb(60, 61, 62);
        let bg_visual = Color::Rgb(70, 71, 72);
        let bg_hover = Color::Rgb(80, 81, 82);
        let bg_highlight = Color::Rgb(90, 91, 92);

        set_enabled(false);
        let original = Theme {
            bg_base,
            bg_terminal,
            scrollbar_bg,
            bg_light,
            bg_dark,
            md_code_bg,
            bg_visual,
            bg_hover,
            bg_highlight,
            ..Theme::current()
        };

        set_enabled(true);
        let cleared = apply(original);
        assert_eq!(cleared.bg_base, Color::Reset);
        assert_eq!(cleared.bg_terminal, Color::Reset);
        assert_eq!(cleared.scrollbar_bg, Color::Reset);
        assert_eq!(cleared.bg_light, bg_light);
        assert_eq!(cleared.bg_dark, Color::Reset);
        assert_eq!(cleared.md_code_bg, Color::Reset);
        assert_eq!(cleared.bg_visual, bg_visual);
        assert_eq!(cleared.bg_hover, bg_hover);
        assert_eq!(cleared.bg_highlight, bg_highlight);

        let restored = cleared.solid();
        assert_eq!(restored.bg_base, bg_base);
        assert_eq!(restored.bg_terminal, bg_terminal);
        assert_eq!(restored.scrollbar_bg, scrollbar_bg);
        assert_eq!(restored.bg_light, bg_light);
        assert_eq!(restored.bg_dark, bg_dark);
        assert_eq!(restored.md_code_bg, md_code_bg);
        assert_eq!(restored.bg_visual, bg_visual);
        assert_eq!(restored.bg_hover, bg_hover);
        assert_eq!(restored.bg_highlight, bg_highlight);
        assert_eq!(restored.prompt_border, original.prompt_border);
        assert_eq!(restored.prompt_border_active, original.prompt_border_active);
    }
}
