import { agent, assistantMessage, defineWorkflow } from "@osolmaz/pi-workflows";

/**
 * One step: Fable writes one slice as its normal reply, so the code shows up live while it is written.
 * In `grok acpx`, open the run, select `build` and press M.
 */
export default defineWorkflow({
  source: import.meta.url,
  name: "watch-slice",
  title: "Fable · watch one slice being written",
  startAt: "build",
  nodes: {
    build: agent({
      agent: "claude",
      model: "claude-fable-5-2",
      allowedTools: [],
      timeoutMs: 20 * 60_000,
      prompt: () => `Write one new Rust file for a ratatui terminal app: crates/codegen/xai-grok-pager/src/views/workflow_panels.rs.

It decides which panels of a workflow home screen are on, and where they go, in the style of abtop: number keys turn panels on and off, and the ones left on share the space.

Panels, by key:
1 Live run (on), 2 Steps (on), 3 Past runs (on), 4 Library (off), 5 Models and harnesses (off), 6 Workflow check (off).

Write:
- \`pub enum Panel\` with its key, its title and its default.
- \`pub struct PanelSet\`: which panels are on. Toggle by key character. At least one panel always stays on. Convert to and from a short string such as "123", ignoring characters it does not know, so the choice can be saved.
- \`pub fn layout(set: &PanelSet, area: Rect) -> Vec<(Panel, Rect)>\`: at 100 columns or wider, 1 and 2 share the top row and the rest share the space below, at most two side by side. Narrower than 100 columns, stack them. No overlaps, no gaps, nothing outside the area. When there is not enough height for every panel to have 4 rows, show only the first ones that fit.
- Unit tests for toggling, the saved string, and layout at 160x50, 80x40 and 80x10.

Use only std and ratatui::layout. Reply with the complete file and nothing else: no code fences, no introduction, no closing remarks.`,
      expectedOutput: assistantMessage(),
    }),
  },
  edges: [],
});
