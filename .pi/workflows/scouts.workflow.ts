import { action, agent, compute, defineWorkflow, idempotentEffect } from "@osolmaz/pi-workflows";
import { snapshot } from "./scouts/sources.mjs";
import { indexSources } from "./scouts/index.mjs";
import { assemble, context, save, scoutPrompt, slices, validate } from "./scouts/packets.mjs";

function scout(id: number) {
  return agent({
    statusDetail: slices[id].title,
    agent: "claude",
    model: "sonnet",
    allowedTools: ["Read", "Grep"],
    timeoutMs: 600_000,
    prompt: ({ outputs }) => scoutPrompt(id, outputs.index),
    expectedOutput:
      '{"examples":["example key"],"ranges":[{"file":"src/…","from":1,"to":5}],"reason":"one sentence","gap":"empty string if sufficient"}. Use [] for unused lists.',
    validate: (value, ctx) => {
      const selection = validate(id, value);
      assemble(id, ctx.outputs.index, selection);
      return selection;
    },
  });
}

function packet(id: number) {
  return action({
    statusDetail: "Check excerpts and save packet " + id,
    effect: idempotentEffect("acpx.scouts.packet" + id),
    timeoutMs: 30_000,
    run: ({ outputs, state }) => save(id, outputs.index, outputs["scout_" + id], state.runId),
  });
}

export default defineWorkflow({
  name: "scouts",
  title: "ACPX scouts · 5 Inspect · 6 Reply · 7 Compare",
  startAt: "index",
  maxSteps: 8,
  nodes: {
    index: action({
      statusDetail: "Check AEL bindings and locate Gortex symbols",
      effect: idempotentEffect("acpx.scouts.index"),
      timeoutMs: 120_000,
      run: async ({ signal }) => {
        const { files, hash } = snapshot();
        const index = { hash, ...(await indexSources(files, signal)) };
        for (const id of [5, 6, 7]) context(id, index);
        return index;
      },
    }),
    scout_5: scout(5),
    packet_5: packet(5),
    scout_6: scout(6),
    packet_6: packet(6),
    scout_7: scout(7),
    packet_7: packet(7),
    summary: compute({
      timeoutMs: 10_000,
      run: ({ outputs }) => [outputs.packet_5, outputs.packet_6, outputs.packet_7],
    }),
  },
  edges: [
    { from: "index", to: "scout_5" },
    { from: "scout_5", to: "packet_5" },
    { from: "packet_5", to: "scout_6" },
    { from: "scout_6", to: "packet_6" },
    { from: "packet_6", to: "scout_7" },
    { from: "scout_7", to: "packet_7" },
    { from: "packet_7", to: "summary" },
  ],
});
