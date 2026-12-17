import { compute, defineWorkflow, includeWorkflow } from "@osolmaz/pi-workflows";
import child from "./w-scouts.workflow.ts";
export default defineWorkflow({
  source: import.meta.url,
  name: "pw-scouts",
  startAt: "start",
  includes: { blk: includeWorkflow(child as any) },
  nodes: { start: compute({ run: () => ({}) }), finish: compute({ run: ({ outputs }) => outputs.blk }) },
  edges: [{ from: "start", to: "blk" }, { from: "blk.done", to: "finish" }],
});
