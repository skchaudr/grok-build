// Change these inputs to reuse the same workflow in a different project.
export const roots = {
  pager: "crates/codegen/xai-grok-pager",
  render: "crates/codegen/xai-grok-pager-render",
  driver: "crates/codegen/xai-grok-pager-bin/src/bin/grok-acpx-acp",
  server: "../pi-workflows/src",
  viewer: "../pi-workflows/tui/src",
  plans: "../aa-cli/workflows",
};

export const slices = [
  {
    id: 5,
    title: "Inspect proposals",
    target: "crates/codegen/xai-grok-pager/src/views/decision_view.rs",
    start: ["pager", "append_gate_section"],
    objective:
      "Render a resolved PI Workflows decision for both the ACPX modal and a future Live Run view. Show the readable summary, ordered presentation blocks, keyed choices and text requirements. Handle narrow widths, Unicode and malformed content without dumping the raw subject.",
    integration:
      "Use the server decision schema and Grok's existing theme and rendering conventions. The integrator supplies resolved content (including large artifacts) and wires the result into gate detail. Keep the renderer independent of modal state, transport and the example piw viewer.",
  },
  {
    id: 6,
    title: "Reply with revision notes",
    target: "crates/codegen/xai-grok-pager/src/views/decision_editor.rs",
    start: ["pager", "answer_request"],
    objective:
      "Provide a reusable local text editor for a selected decision choice, usable in ACPX and a future Live Run view. Support Unicode editing, multiline paste, literal shortcut characters, prompt and UTF-16 length validation, review, confirm and cancel.",
    integration:
      "Use the existing gate answer path. The editor returns the user's action and text. The integrator owns keyboard and paste routing, request and choice identity, stale decisions and sending the response. Preserve simple choices and native flow behavior.",
  },
  {
    id: 7,
    title: "Compare plan revisions",
    target: ".pi/workflows/plan-comparison.ts",
    start: ["server", "DecisionPresentationBlock"],
    objective:
      "Compare two consecutive successful proposals. Show additions, removals, moves and meaningful changes to tasks, ownership, model, permissions and verification. Handle first proposals and ambiguous IDs explicitly.",
    integration:
      "A future plan gate will prepend the returned DecisionPresentationBlock[] to the current plan. Export pure comparePlans(previous: Plan | null, current: Plan). Use the selectable AA plan as precedent. Proposed additions to its slice shape are stable string id, agent, model and allowedTools: string[]. The integrator provides the attempts and preserves IDs across reorders. No Rust or AA edits.",
  },
];
