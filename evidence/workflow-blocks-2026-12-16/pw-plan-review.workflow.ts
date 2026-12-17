import { compute, defineWorkflow, includeWorkflow } from "@osolmaz/pi-workflows";
import child from "./w-plan-review.workflow.ts";
export default defineWorkflow({
  source: import.meta.url,
  name: "pw-plan-review",
  startAt: "start",
  includes: { blk: includeWorkflow(child as any) },
  nodes: { start: compute({ run: () => ({}) }), finish: compute({ run: ({ outputs }) => outputs.blk }) },
  edges: [{ from: "start", to: "blk" }, { from: "blk.approved", to: "finish" }, { from: "blk.cancelled", to: "finish" }],
});
