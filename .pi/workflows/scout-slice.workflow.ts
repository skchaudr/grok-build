// @workflow-input id! integer Slice number 1–10. Try 5 for proposal inspection.
import { action, agent, defineWorkflow, idempotentEffect } from "@osolmaz/pi-workflows";
import { scout, locations } from "./scouts.workflow.ts";
import { roots, slices } from "./lib/briefs.mjs";
import { workbench } from "./lib/workbench.mjs";
import { query } from "./lib/gortex.mjs";
import { assemble, save } from "./lib/packets.mjs";
import { join } from "node:path";
import { homedir } from "node:os";
function brief(input: unknown) {
  const slice = [...slices, ...workbench].find((s) => s.id === (input as { id?: number })?.id);
  if (!slice) throw Error("Pass a defined numeric slice id.");
  return slice;
}
const template = scout(slices[0]);
export default defineWorkflow({
  name: "scout-slice",
  exits: { packet: { from: "packet" } },
  startAt: "index",
  title: ({ input }) => "Scout · " + brief(input).title,
  nodes: {
    index: action({
      effect: idempotentEffect("slice.index"),
      timeoutMs: 180000,
      run: async ({ input, signal }) => {
        const {
          id,
          start: [root, symbol],
        } = brief(input);
        const [result] = await query(roots[root], "search", [symbol], signal);
        return { [id]: { root, ...result } };
      },
    }),
    scout: agent({
      ...template,
      statusDetail: "Select integration excerpts",
      prompt: (ctx) => scout(brief(ctx.input)).prompt(ctx),
    }),
    packet: action({
      effect: idempotentEffect("slice.packet"),
      timeoutMs: 30000,
      run: ({ input, outputs, state }) => {
        const began =
          [...(state.steps ?? [])].reverse().find((step) => step.nodeId === "scout")?.startedAt ??
          state.startedAt;
        return save(
          assemble(brief(input), outputs.scout, locations(), Date.parse(began)),
          state.runId,
          join(homedir(), ".pi/agent/workflows/scout-packets"),
        );
      },
    }),
  },
  edges: [
    { from: "index", to: "scout" },
    { from: "scout", to: "packet" },
  ],
});
