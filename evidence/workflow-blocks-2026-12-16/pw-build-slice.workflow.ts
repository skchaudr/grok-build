import { compute, defineWorkflow, includeWorkflow } from "@osolmaz/pi-workflows";
import child from "./w-build-slice.workflow.ts";
export default defineWorkflow({
  source: import.meta.url,
  name: "pw-build-slice",
  startAt: "start",
  includes: { blk: includeWorkflow(child as any) },
  nodes: { start: compute({ run: () => ({}) }), finish: compute({ run: ({ outputs }) => outputs.blk }) },
  edges: [{ from: "start", to: "blk" }, { from: "blk.built", to: "finish" }],
});
