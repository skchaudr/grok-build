//! The short Pi list shown before anyone searches.
//!
//! Every embedded theme stays registered and reachable by name; this only decides what the picker opens with.
//! Picked to differ from each other and from the Zed ports, which already cover Nord, Catppuccin, Rosé Pine,
//! Tokyo Night and Dracula.

use super::registry::{PiThemeMeta, list_themes};

/// Embedded themes listed up front, by JSON `name`.
const CURATED: &[&str] = &[
    "amethyst",
    "dark",
    "dark-forest",
    "dark-gruvbox",
    "dark-monochrome",
    "dark-ocean",
    "dark-retro",
    "dark-sakura",
    "dark-solarized",
    "dark-synthwave",
    "dark-terminal",
    "dark-volcanic",
    "light",
    "light-coral",
    "light-github",
    "light-gruvbox",
    "light-lavender",
    "light-mint",
    "light-paper",
    "titanium",
    "transparent",
    "transparent-light",
];

/// The curated themes, every theme loaded from a file, and `current_id` when it names a theme outside both.
pub fn curated_themes(current_id: &str) -> Vec<PiThemeMeta> {
    list_themes()
        .into_iter()
        .filter(|meta| {
            !meta.builtin || CURATED.contains(&meta.name.as_str()) || meta.id == current_id
        })
        .collect()
}
