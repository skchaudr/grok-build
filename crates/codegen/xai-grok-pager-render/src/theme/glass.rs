//! Glass: page backgrounds become `Color::Reset`, so a transparent or blurred terminal shows through.
//!
//! [`Theme::current`] is the only place that applies it. Text, accents, code blocks, the band behind the user's
//! messages and selections keep the theme's colours. Three rules keep the rest of the program readable:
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

/// The page colours glass took out of the current palette.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Page {
    base: Color,
    terminal: Color,
    scrollbar: Color,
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
    }));
    if SOLID.with(Cell::get) {
        return theme;
    }
    Theme {
        bg_base: Color::Reset,
        bg_terminal: Color::Reset,
        scrollbar_bg: Color::Reset,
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

    /// This palette with its opaque page backgrounds back, for a popup that was handed the page's theme.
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
                ..self
            },
            None => self,
        }
    }
}
