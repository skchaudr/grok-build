import { compute, defineWorkflow, includeWorkflow } from "@osolmaz/pi-workflows";
import child from "/Users/sab-mini/repos/grok-build/.pi/workflows/build-slice.workflow.ts";
export default defineWorkflow({
  source: import.meta.url,
  name: "p-build-slice",
  startAt: "start",
  includes: { blk: includeWorkflow(child) },
  nodes: { start: compute({ run: () => ({}) }) },
  edges: [{ from: "start", to: "blk" }],
});
