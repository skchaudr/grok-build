//! The question whose answer is on screen, once the question itself has scrolled off the top.

use super::ScrollbackState;
use crate::scrollback::block::RenderBlock;
use crate::scrollback::entry::EntryId;

impl ScrollbackState {
    /// The last prompt that starts above the viewport, with the first line of its text. As of the last layout.
    ///
    /// A prompt counts from the moment its first line is gone: a line that shows it above the chat then takes exactly
    /// the row it had, so nothing jumps while scrolling past it.
    pub(crate) fn question_above(&self) -> Option<(EntryId, String)> {
        let cache = self.layout_cache.as_ref()?;
        let range = self.visible_entry_range();
        let (top, _) = self.viewport_virtual_bounds()?;
        let prompt = cache
            .prompt_descriptors
            .iter()
            .rfind(|prompt| range.contains(&prompt.entry_idx) && prompt.y_virtual < top)?;
        let (id, entry) = self.entries.get_index(prompt.entry_idx)?;
        let RenderBlock::UserPrompt(block) = &entry.block else {
            return None;
        };
        let line = block
            .text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())?;
        Some((*id, line.to_owned()))
    }
}
